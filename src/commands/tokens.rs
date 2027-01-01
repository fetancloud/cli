use std::future::Future;
use std::io::{self, IsTerminal};

use anyhow::Result;
use clap::{Args, Subcommand};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::api::ApiClient;
use crate::commands::account;
use crate::context::Context;
use crate::error::{ApiError, CliError};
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
struct NewToken {
    name: String,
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

async fn reauth_interactive(ctx: &Context) -> Result<()> {
    if ctx.globals.json || ctx.store.env_token.is_some() || !io::stdin().is_terminal() {
        return Err(CliError::ReauthRequired.into());
    }
    account::reauth(ctx).await
}

async fn with_reauth<T, F, Fut, R, RFut>(ctx: &Context, mut action: F, mut reauth: R) -> Result<T>
where
    F: FnMut(ApiClient) -> Fut,
    Fut: Future<Output = Result<T>>,
    R: FnMut() -> RFut,
    RFut: Future<Output = Result<()>>,
{
    let api = ctx.team().await?;
    let team_id = api.team_id.clone();
    match action(api).await {
        Err(err) if is_stale_session(&err) => {
            reauth().await?;
            action(ApiClient {
                team_id,
                ..ctx.signed_in()?
            })
            .await
        }
        result => result,
    }
}

async fn run_with_reauth<T, F, Fut>(ctx: &Context, action: F) -> Result<T>
where
    F: FnMut(ApiClient) -> Fut,
    Fut: Future<Output = Result<T>>,
{
    with_reauth(ctx, action, || reauth_interactive(ctx)).await
}

async fn reauth_for_create(ctx: &Context, allow_device_flow: bool) -> Result<()> {
    if !allow_device_flow {
        return reauth_interactive(ctx).await;
    }
    if ctx.store.env_token.is_some() {
        return Err(CliError::ReauthEnvToken.into());
    }
    account::reauth_device(ctx).await
}

async fn create(ctx: &Context, args: CreateArgs) -> Result<()> {
    let name = args.name;
    let expires_in = args.expiry;
    let allow_device_flow = args.reauth;
    let response = with_reauth(
        ctx,
        |api| {
            let body = NewToken {
                name: name.clone(),
                expires_in,
            };
            async move {
                api.post::<Value>(&["organizations", "api-keys"], body)
                    .await
            }
        },
        || reauth_for_create(ctx, allow_device_flow),
    )
    .await?;
    ctx.show(response, |created: Created| {
        let name = created.name.unwrap_or(name);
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
    let tokens: Vec<Value> = run_with_reauth(ctx, |api| async move {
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
    let revoked: Revoked = run_with_reauth(ctx, |api| {
        let id = id.to_owned();
        async move { api.delete(&["organizations", "api-keys", &id]).await }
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

    use serde_json::{Value, json};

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
        Command::Create(CreateArgs {
            name: "ci".to_owned(),
            expiry: Some(30 * 86_400),
            reauth: false,
        })
        .run(&ctx)
        .await
        .unwrap();

        let requests = server.requests();
        assert_eq!(requests.len(), 1);
        let request = &requests[0];
        assert_eq!(request.method, "POST");
        assert_eq!(request.target, "/v1/organizations/api-keys");
        assert_eq!(request.headers["authorization"], "Bearer tok_1");
        assert_eq!(request.headers["fetan-team"], "team_1");
        let body: Value = serde_json::from_slice(&request.body).unwrap();
        assert_eq!(body, json!({ "name": "ci", "expiresIn": 2_592_000 }));
    }

    #[tokio::test]
    async fn creates_a_token_that_never_expires_by_default() {
        let server = TestServer::start(|_| {
            Reply::json(
                200,
                json!({ "id": "akey_1", "name": "ci", "key": "fetan_secret" }),
            )
        })
        .await;
        let dir = tempfile::tempdir().unwrap();
        let ctx = context(&server, dir.path());
        Command::Create(CreateArgs {
            name: "ci".to_owned(),
            expiry: None,
            reauth: false,
        })
        .run(&ctx)
        .await
        .unwrap();

        let request = &server.requests()[0];
        let body: Value = serde_json::from_slice(&request.body).unwrap();
        assert_eq!(body, json!({ "name": "ci" }));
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
    async fn reports_actionable_reauth_when_noninteractive() {
        let server = TestServer::start(|_| {
            Reply::json(
                403,
                json!({
                    "code": "FORBIDDEN",
                    "message": "Your session is too old for this action. Sign in again.",
                    "reason": { "type": "SESSION_NOT_FRESH" },
                }),
            )
        })
        .await;
        let dir = tempfile::tempdir().unwrap();
        let ctx = context(&server, dir.path());
        let err = Command::Create(CreateArgs {
            name: "ci".to_owned(),
            expiry: None,
            reauth: false,
        })
        .run(&ctx)
        .await
        .unwrap_err();
        let json = to_json(&err);
        assert_eq!(json["error"]["code"], "reauth_required");
        let message = json["error"]["message"].as_str().unwrap();
        assert!(message.contains("fetan login"));
        assert!(message.contains("--reauth"));
        assert_eq!(server.requests().len(), 1);
    }

    #[tokio::test]
    async fn retries_with_a_fresh_token_after_reauth() {
        let server = TestServer::start(|request| {
            match request.headers.get("authorization").map(String::as_str) {
                Some("Bearer old") => Reply::json(
                    403,
                    json!({
                        "code": "FORBIDDEN",
                        "message": "Your session is too old.",
                        "reason": { "type": "SESSION_NOT_FRESH" },
                    }),
                ),
                Some("Bearer fresh") => {
                    Reply::json(200, json!({ "items": [], "nextCursor": null }))
                }
                _ => Reply::new(401, ""),
            }
        })
        .await;
        let dir = tempfile::tempdir().unwrap();
        let mut ctx = context(&server, dir.path());
        ctx.globals.json = false;
        ctx.store.env_token = None;
        ctx.store.save_token("old".to_owned()).unwrap();

        let result: Result<Value> = with_reauth(
            &ctx,
            |api| async move { api.get(&["organizations", "api-keys"], ()).await },
            || async {
                ctx.store.save_token("fresh".to_owned())?;
                Ok(())
            },
        )
        .await;
        result.unwrap();

        let requests = server.requests();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].headers["authorization"], "Bearer old");
        assert_eq!(requests[1].headers["authorization"], "Bearer fresh");
        assert_eq!(requests[1].headers["fetan-team"], "team_1");
    }

    #[tokio::test]
    async fn create_with_reauth_approves_device_flow_and_retries_with_team() {
        let seen = AtomicUsize::new(0);
        let server = TestServer::start(move |request| {
            match (request.method.as_str(), request.target.as_str()) {
                ("POST", "/v1/organizations/api-keys") => {
                    match request.headers.get("authorization").map(String::as_str) {
                        Some("Bearer old") => stale_session(),
                        Some("Bearer fresh") => Reply::json(
                            200,
                            json!({
                                "id": "akey_1",
                                "name": "ci",
                                "key": "fetan_secret",
                            }),
                        ),
                        _ => Reply::new(401, ""),
                    }
                }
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
                ("POST", "/v1/accounts/device/token") => {
                    if seen.fetch_add(1, Ordering::SeqCst) == 0 {
                        Reply::json(
                            400,
                            json!({
                                "error": "authorization_pending",
                                "error_description": "Not yet",
                            }),
                        )
                    } else {
                        Reply::json(200, json!({ "access_token": "fresh" }))
                    }
                }
                _ => Reply::new(404, ""),
            }
        })
        .await;
        let dir = tempfile::tempdir().unwrap();
        let ctx = saved_session(&server, dir.path());
        Command::Create(CreateArgs {
            name: "ci".to_owned(),
            expiry: None,
            reauth: true,
        })
        .run(&ctx)
        .await
        .unwrap();

        let requests = server.requests();
        assert_eq!(requests.len(), 5);
        assert_eq!(requests[0].headers["authorization"], "Bearer old");
        assert_eq!(requests[0].headers["fetan-team"], "team_1");
        assert_eq!(requests[1].method, "POST");
        assert_eq!(requests[1].target, "/v1/accounts/device/code");
        assert!(!requests[1].headers.contains_key("authorization"));
        let body: Value = serde_json::from_slice(&requests[1].body).unwrap();
        assert_eq!(body, json!({ "client_id": "fetan-cli" }));
        assert_eq!(requests[2].target, "/v1/accounts/device/token");
        let body: Value = serde_json::from_slice(&requests[2].body).unwrap();
        assert_eq!(body["device_code"], "device_1");
        assert_eq!(body["client_id"], "fetan-cli");
        assert_eq!(requests[3].target, "/v1/accounts/device/token");
        assert_eq!(requests[4].target, "/v1/organizations/api-keys");
        assert_eq!(requests[4].headers["authorization"], "Bearer fresh");
        assert_eq!(requests[4].headers["fetan-team"], "team_1");
        let body: Value = serde_json::from_slice(&requests[4].body).unwrap();
        assert_eq!(body, json!({ "name": "ci" }));
        assert_eq!(ctx.store.saved_token().unwrap().as_deref(), Some("fresh"));
    }

    #[tokio::test]
    async fn create_without_reauth_keeps_failing_for_json_saved_session() {
        let server = TestServer::start(|_| stale_session()).await;
        let dir = tempfile::tempdir().unwrap();
        let ctx = saved_session(&server, dir.path());
        let err = Command::Create(CreateArgs {
            name: "ci".to_owned(),
            expiry: None,
            reauth: false,
        })
        .run(&ctx)
        .await
        .unwrap_err();
        assert_eq!(to_json(&err)["error"]["code"], "reauth_required");
        assert_eq!(server.requests().len(), 1);
        assert_eq!(ctx.store.saved_token().unwrap().as_deref(), Some("old"));
    }

    #[tokio::test]
    async fn create_with_reauth_never_replaces_fetan_token() {
        let server = TestServer::start(|_| stale_session()).await;
        let dir = tempfile::tempdir().unwrap();
        let ctx = context(&server, dir.path());
        ctx.store.save_token("saved".to_owned()).unwrap();
        let err = Command::Create(CreateArgs {
            name: "ci".to_owned(),
            expiry: None,
            reauth: true,
        })
        .run(&ctx)
        .await
        .unwrap_err();
        let json = to_json(&err);
        assert_eq!(json["error"]["code"], "reauth_required");
        assert!(
            json["error"]["message"]
                .as_str()
                .unwrap()
                .contains("FETAN_TOKEN")
        );
        let requests = server.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].headers["authorization"], "Bearer tok_1");
        assert_eq!(ctx.store.saved_token().unwrap().as_deref(), Some("saved"));
    }

    #[tokio::test]
    async fn create_with_reauth_only_reacts_to_session_not_fresh() {
        let server = TestServer::start(|_| {
            Reply::json(
                403,
                json!({
                    "code": "FORBIDDEN",
                    "message": "No access to this organization.",
                }),
            )
        })
        .await;
        let dir = tempfile::tempdir().unwrap();
        let ctx = saved_session(&server, dir.path());
        let err = Command::Create(CreateArgs {
            name: "ci".to_owned(),
            expiry: None,
            reauth: true,
        })
        .run(&ctx)
        .await
        .unwrap_err();
        assert_eq!(to_json(&err)["error"]["code"], "forbidden");
        assert_eq!(server.requests().len(), 1);
        assert_eq!(ctx.store.saved_token().unwrap().as_deref(), Some("old"));
    }

    #[tokio::test]
    async fn create_with_reauth_retries_only_once_after_approval() {
        let server = TestServer::start(|request| {
            match (request.method.as_str(), request.target.as_str()) {
                ("POST", "/v1/organizations/api-keys") => stale_session(),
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
                ("POST", "/v1/accounts/device/token") => {
                    Reply::json(200, json!({ "access_token": "fresh" }))
                }
                _ => Reply::new(404, ""),
            }
        })
        .await;
        let dir = tempfile::tempdir().unwrap();
        let mut ctx = saved_session(&server, dir.path());
        ctx.globals.json = false;
        let err = Command::Create(CreateArgs {
            name: "ci".to_owned(),
            expiry: None,
            reauth: true,
        })
        .run(&ctx)
        .await
        .unwrap_err();
        assert_eq!(to_json(&err)["error"]["code"], "forbidden");
        let requests = server.requests();
        assert_eq!(requests.len(), 4);
        assert_eq!(
            requests
                .iter()
                .filter(|request| request.target == "/v1/organizations/api-keys")
                .count(),
            2
        );
        assert_eq!(
            requests
                .iter()
                .filter(|request| request.target == "/v1/accounts/device/code")
                .count(),
            1
        );
        assert_eq!(requests[0].headers["authorization"], "Bearer old");
        assert_eq!(requests[3].headers["authorization"], "Bearer fresh");
        assert_eq!(ctx.store.saved_token().unwrap().as_deref(), Some("fresh"));
    }
}
