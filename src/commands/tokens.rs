use anyhow::Result;
use clap::{Args, Subcommand};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::api::ApiClient;
use crate::commands::account;
use crate::context::Context;
use crate::error::ApiError;
use crate::output::{or_dash, yes_no};

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Create an API token scoped to a team
    Create(CreateArgs),
    /// List organization API tokens
    Ls,
    /// Revoke an API token
    Revoke {
        /// Token id
        id: String,
    },
}

#[derive(Debug, Args)]
pub struct CreateArgs {
    /// Token name
    #[arg(long)]
    name: String,
    /// When the token expires (for example 30d, 90d, or 1y)
    #[arg(long, value_name = "DURATION", value_parser = parse_expiry)]
    expiry: Option<u64>,
    /// If the saved session is stale, print approval details to stderr and wait
    #[arg(long)]
    reauth: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct NewToken<'a> {
    name: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    expires_in: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Created {
    id: String,
    name: Option<String>,
    key: String,
    expires_at: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Token {
    id: String,
    name: Option<String>,
    prefix: Option<String>,
    start: Option<String>,
    enabled: bool,
    expires_at: Option<String>,
    created_at: String,
    teams: Teams,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Teams {
    All { all: bool },
    Ids { ids: Vec<String> },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Revoked {
    id: String,
    name: Option<String>,
}

impl Command {
    pub async fn run(self, ctx: &Context) -> Result<()> {
        match self {
            Self::Create(args) => create(ctx, args).await,
            Self::Ls => list(ctx).await,
            Self::Revoke { id } => revoke(ctx, &id).await,
        }
    }
}

fn parse_expiry(value: &str) -> Result<u64, String> {
    let value = value.trim();
    let error = || "Use a duration from 1d to 365d, such as 30d, 90d, or 1y.".to_owned();
    let unit = value.chars().last().ok_or_else(error)?;
    let days = value[..value.len() - unit.len_utf8()]
        .parse::<u64>()
        .map_err(|_| error())?;
    let multiplier = match unit.to_ascii_lowercase() {
        'd' => 1,
        'w' => 7,
        'y' => 365,
        _ => return Err(error()),
    };
    let days = days
        .checked_mul(multiplier)
        .filter(|days| (1..=365).contains(days))
        .ok_or_else(error)?;
    Ok(days * 86_400)
}

fn is_stale_session(err: &anyhow::Error) -> bool {
    err.downcast_ref::<ApiError>().is_some_and(|err| {
        err.reason.as_deref() == Some("SESSION_NOT_FRESH")
            || err.code.as_deref() == Some("session_not_fresh")
    })
}

async fn with_reauth<T>(
    ctx: &Context,
    allow_device_flow: bool,
    mut action: impl AsyncFnMut(&ApiClient) -> Result<T>,
) -> Result<T> {
    let mut api = ctx.team().await?;
    let result = action(&api).await;
    if result.as_ref().is_err_and(is_stale_session) {
        account::reauth(ctx, allow_device_flow).await?;
        api.token = Some(ctx.store.token()?);
        return action(&api).await;
    }
    result
}

async fn create(ctx: &Context, args: CreateArgs) -> Result<()> {
    let response: Value = with_reauth(ctx, args.reauth, async |api| {
        api.post(
            &["organizations", "api-keys"],
            NewToken {
                name: &args.name,
                expires_in: args.expiry,
            },
        )
        .await
    })
    .await?;
    ctx.show(response, |created: Created| {
        let name = created.name.unwrap_or(args.name);
        println!("Created token {name} ({}).", created.id);
        println!("Token: {}", created.key);
        if let Some(expires_at) = created.expires_at {
            ctx.note(format!("Expires at {expires_at}."));
        }
        ctx.note("Save this token now. It won't be shown again.");
        Ok(())
    })
}

async fn list(ctx: &Context) -> Result<()> {
    let tokens: Vec<Value> = with_reauth(ctx, false, async |api| {
        api.get_all(&["organizations", "api-keys"], ()).await
    })
    .await?;
    ctx.list(
        tokens,
        "No tokens yet. Create one with `fetan tokens create --name <name> --team <id>`.",
        [
            "ID", "NAME", "PREFIX", "TEAMS", "ENABLED", "EXPIRES", "CREATED",
        ],
        |token: Token| {
            let prefix = token
                .start
                .or(token.prefix)
                .unwrap_or_else(|| "-".to_owned());
            let name = token.name.unwrap_or_else(|| "-".to_owned());
            let teams = match token.teams {
                Teams::All { all } if all => "all".to_owned(),
                Teams::All { .. } => "-".to_owned(),
                Teams::Ids { ids } if ids.is_empty() => "-".to_owned(),
                Teams::Ids { ids } => ids.join(", "),
            };
            [
                token.id,
                name,
                prefix,
                teams,
                yes_no(token.enabled),
                or_dash(token.expires_at),
                token.created_at,
            ]
        },
    )
}

async fn revoke(ctx: &Context, id: &str) -> Result<()> {
    ctx.confirm(format!("Revoke token {id}?"))?;
    let revoked: Revoked = with_reauth(ctx, false, async |api| {
        api.delete(&["organizations", "api-keys", id]).await
    })
    .await?;
    let name = revoked.name.unwrap_or_else(|| revoked.id.clone());
    ctx.report(
        json!({ "revoked": true, "id": revoked.id, "name": name }),
        format!("Revoked {name} ({}).", revoked.id),
    )
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use serde_json::json;

    use super::*;
    use crate::api::ApiClient;
    use crate::config::Store;
    use crate::context::GlobalOptions;
    use crate::error::to_json;
    use crate::test_server::{Reply, TestServer};

    fn context(server: &TestServer, dir: &Path) -> Context {
        Context {
            globals: GlobalOptions {
                team: Some("team_1".to_owned()),
                yes: true,
                json: true,
                ..Default::default()
            },
            store: Store {
                config_dir: dir.join("config"),
                cwd: dir.to_owned(),
                env_token: Some("tok_1".to_owned()),
            },
            api: ApiClient::new(&server.url("/v1")).unwrap(),
        }
    }

    fn saved_session(server: &TestServer, dir: &Path) -> Context {
        let mut ctx = context(server, dir);
        ctx.store.env_token = None;
        ctx.store.save_token("old".to_owned()).unwrap();
        ctx
    }

    fn create_cmd(expiry: Option<u64>, reauth: bool) -> Command {
        Command::Create(CreateArgs {
            name: "ci".to_owned(),
            expiry,
            reauth,
        })
    }

    fn stale_session() -> Reply {
        Reply::json(
            403,
            json!({
                "code": "FORBIDDEN",
                "message": "Your session is too old for this action.",
                "reason": { "type": "SESSION_NOT_FRESH" },
            }),
        )
    }

    async fn device_reauth_server(accept_fresh: bool) -> TestServer {
        let polls = AtomicUsize::new(0);
        TestServer::start(
            move |request| match (request.method.as_str(), request.target.as_str()) {
                ("POST", "/v1/organizations/api-keys") => match (
                    accept_fresh,
                    request.headers.get("authorization").map(String::as_str),
                ) {
                    (true, Some("Bearer fresh")) => Reply::json(
                        200,
                        json!({ "id": "akey_1", "name": "ci", "key": "fetan_secret" }),
                    ),
                    (_, Some("Bearer old") | Some("Bearer fresh")) => stale_session(),
                    _ => Reply::new(401, ""),
                },
                ("POST", "/v1/accounts/device/code") => Reply::json(
                    200,
                    json!({
                        "device_code": "device_1",
                        "user_code": "ABCD-EFGH",
                        "verification_uri_complete": "https://fetan.cloud/device?code=ABCD-EFGH",
                        "expires_in": 600,
                        "interval": 0,
                    }),
                ),
                ("POST", "/v1/accounts/device/token")
                    if accept_fresh && polls.fetch_add(1, Ordering::SeqCst) == 0 =>
                {
                    Reply::json(
                        400,
                        json!({
                            "error": "authorization_pending",
                            "error_description": "Not yet",
                        }),
                    )
                }
                ("POST", "/v1/accounts/device/token") => {
                    Reply::json(200, json!({ "access_token": "fresh" }))
                }
                _ => Reply::new(404, ""),
            },
        )
        .await
    }

    #[test]
    fn parses_expiry_durations_in_days() {
        assert_eq!(parse_expiry("30d").unwrap(), 30 * 86_400);
        assert_eq!(parse_expiry("2w").unwrap(), 14 * 86_400);
        assert_eq!(parse_expiry("1y").unwrap(), 365 * 86_400);
        assert!(parse_expiry("12h").is_err());
        assert!(parse_expiry("0d").is_err());
        assert!(parse_expiry("366d").is_err());
    }

    #[tokio::test]
    async fn creates_a_team_scoped_token() {
        let server = TestServer::start(|request| match &*request.target {
            "/v1/organizations/api-keys" => Reply::json(
                200,
                json!({
                    "id": "akey_1",
                    "name": "ci",
                    "key": "fetan_secret",
                    "expiresAt": "2027-01-01T00:00:00.000Z",
                }),
            ),
            _ => Reply::new(404, ""),
        })
        .await;
        let dir = tempfile::tempdir().unwrap();
        let ctx = context(&server, dir.path());
        create_cmd(Some(30 * 86_400), false)
            .run(&ctx)
            .await
            .unwrap();
        create_cmd(None, false).run(&ctx).await.unwrap();

        let requests = server.requests();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].method, "POST");
        assert_eq!(requests[0].target, "/v1/organizations/api-keys");
        assert_eq!(requests[0].headers["authorization"], "Bearer tok_1");
        assert_eq!(requests[0].headers["fetan-team"], "team_1");
        assert_eq!(
            requests[0].json(),
            json!({ "name": "ci", "expiresIn": 2_592_000 })
        );
        assert_eq!(requests[1].json(), json!({ "name": "ci" }));
    }

    #[tokio::test]
    async fn lists_tokens_with_pagination() {
        let server = TestServer::start(|request| match &*request.target {
            "/v1/organizations/api-keys?limit=100" => Reply::json(
                200,
                json!({
                    "items": [{
                        "id": "akey_1",
                        "name": "ci",
                        "start": "fetan_abcdef",
                        "prefix": "fetan_",
                        "teams": { "ids": ["team_1"] },
                        "enabled": true,
                        "expiresAt": null,
                        "createdAt": "2026-01-01T00:00:00.000Z",
                    }],
                    "nextCursor": "1",
                }),
            ),
            "/v1/organizations/api-keys?limit=100&cursor=1" => Reply::json(
                200,
                json!({
                    "items": [{
                        "id": "akey_2",
                        "name": "ops",
                        "start": "fetan_ghijkl",
                        "prefix": "fetan_",
                        "teams": { "all": true },
                        "enabled": false,
                        "expiresAt": "2027-01-01T00:00:00.000Z",
                        "createdAt": "2025-01-01T00:00:00.000Z",
                    }],
                    "nextCursor": null,
                }),
            ),
            _ => Reply::new(404, ""),
        })
        .await;
        let dir = tempfile::tempdir().unwrap();
        let ctx = context(&server, dir.path());
        Command::Ls.run(&ctx).await.unwrap();

        let requests = server.requests();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].method, "GET");
        assert_eq!(requests[0].target, "/v1/organizations/api-keys?limit=100");
        assert_eq!(requests[0].headers["fetan-team"], "team_1");
        assert_eq!(
            requests[1].target,
            "/v1/organizations/api-keys?limit=100&cursor=1"
        );
    }

    #[tokio::test]
    async fn revokes_a_token() {
        let server =
            TestServer::start(
                |request| match (request.method.as_str(), request.target.as_str()) {
                    ("DELETE", "/v1/organizations/api-keys/akey_1") => {
                        Reply::json(200, json!({ "id": "akey_1", "name": "ci" }))
                    }
                    _ => Reply::new(404, ""),
                },
            )
            .await;
        let dir = tempfile::tempdir().unwrap();
        let ctx = context(&server, dir.path());
        Command::Revoke {
            id: "akey_1".to_owned(),
        }
        .run(&ctx)
        .await
        .unwrap();

        let requests = server.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].method, "DELETE");
        assert_eq!(requests[0].target, "/v1/organizations/api-keys/akey_1");
        assert_eq!(requests[0].headers["authorization"], "Bearer tok_1");
        assert_eq!(requests[0].headers["fetan-team"], "team_1");
    }

    #[tokio::test]
    async fn only_reauths_stale_saved_sessions_when_opted_in() {
        for (env_token, reauth) in [(Some("tok_1"), false), (None, false), (Some("tok_1"), true)] {
            let server = TestServer::start(|_| stale_session()).await;
            let dir = tempfile::tempdir().unwrap();
            let mut ctx = saved_session(&server, dir.path());
            ctx.store.env_token = env_token.map(str::to_owned);

            let err = create_cmd(None, reauth).run(&ctx).await.unwrap_err();
            assert_eq!(to_json(&err)["error"]["code"], "reauth_required");
            if reauth {
                assert!(err.to_string().contains("FETAN_TOKEN"));
            } else {
                assert!(err.to_string().contains("fetan login"));
                assert!(err.to_string().contains("--reauth"));
            }
            let requests = server.requests();
            assert_eq!(requests.len(), 1);
            assert_eq!(
                requests[0].headers["authorization"],
                format!("Bearer {}", env_token.unwrap_or("old"))
            );
            assert_eq!(ctx.store.saved_token().unwrap().as_deref(), Some("old"));
        }
    }

    #[tokio::test]
    async fn reauth_never_retries_a_permission_denial() {
        let server = TestServer::start(|_| {
            Reply::json(
                403,
                json!({
                    "code": "FORBIDDEN", "message": "No access"
                }),
            )
        })
        .await;
        let dir = tempfile::tempdir().unwrap();
        let ctx = saved_session(&server, dir.path());
        let err = create_cmd(None, true).run(&ctx).await.unwrap_err();
        assert_eq!(to_json(&err)["error"]["code"], "forbidden");
        assert_eq!(err.to_string(), "No access");
        assert_eq!(server.requests().len(), 1);
        assert_eq!(ctx.store.saved_token().unwrap().as_deref(), Some("old"));
    }

    #[tokio::test]
    async fn create_with_reauth_approves_device_flow_and_retries_with_team() {
        let server = device_reauth_server(true).await;
        let dir = tempfile::tempdir().unwrap();
        let ctx = saved_session(&server, dir.path());
        create_cmd(None, true).run(&ctx).await.unwrap();

        let requests = server.requests();
        assert_eq!(requests.len(), 5);
        assert_eq!(requests[0].headers["authorization"], "Bearer old");
        assert_eq!(requests[0].headers["fetan-team"], "team_1");
        assert_eq!(requests[1].method, "POST");
        assert_eq!(requests[1].target, "/v1/accounts/device/code");
        assert!(!requests[1].headers.contains_key("authorization"));
        assert_eq!(requests[1].json(), json!({ "client_id": "fetan-cli" }));
        assert_eq!(requests[2].target, "/v1/accounts/device/token");
        let poll = requests[2].json();
        assert_eq!(poll["device_code"], "device_1");
        assert_eq!(poll["client_id"], "fetan-cli");
        assert_eq!(requests[3].target, "/v1/accounts/device/token");
        assert_eq!(requests[4].target, "/v1/organizations/api-keys");
        assert_eq!(requests[4].headers["authorization"], "Bearer fresh");
        assert_eq!(requests[4].headers["fetan-team"], "team_1");
        assert_eq!(requests[4].json(), json!({ "name": "ci" }));
        assert_eq!(ctx.store.saved_token().unwrap().as_deref(), Some("fresh"));
    }

    #[tokio::test]
    async fn create_with_reauth_retries_only_once_after_approval() {
        let server = device_reauth_server(false).await;
        let dir = tempfile::tempdir().unwrap();
        let mut ctx = saved_session(&server, dir.path());
        ctx.globals.json = false;
        let err = create_cmd(None, true).run(&ctx).await.unwrap_err();
        assert_eq!(to_json(&err)["error"]["code"], "forbidden");

        let requests = server.requests();
        let paths: Vec<_> = requests.iter().map(|r| r.target.as_str()).collect();
        assert_eq!(
            paths,
            [
                "/v1/organizations/api-keys",
                "/v1/accounts/device/code",
                "/v1/accounts/device/token",
                "/v1/organizations/api-keys",
            ]
        );
        assert_eq!(requests[0].headers["authorization"], "Bearer old");
        assert_eq!(requests[3].headers["authorization"], "Bearer fresh");
        assert_eq!(requests[3].headers["fetan-team"], "team_1");
        assert_eq!(ctx.store.saved_token().unwrap().as_deref(), Some("fresh"));
    }
}
