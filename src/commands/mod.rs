mod account;
mod ai;
mod apps;
mod connections;
mod cron;
mod db;
mod deploy;
mod deployments;
mod dns;
mod domains;
mod env;
mod guide;
mod integrations;
mod link;
mod logs;
mod open;
mod pulse;
mod push;
mod registry;
mod run;
mod ssh;
mod storage;
mod tokens;
mod tunnel;
pub mod upgrade;
mod volumes;

use anyhow::Result;
use clap::{Parser, Subcommand};

use crate::context::{Context, GlobalOptions};

const SIZES: [&str; 7] = [
    "nano", "micro", "small", "medium", "large", "xlarge", "2xlarge",
];

/// Deploy and manage Fetan applications.
#[derive(Debug, Parser)]
#[command(
    name = "fetan",
    version,
    after_help = "Using a coding agent? Tell it to run `fetan guide`."
)]
pub struct Cli {
    #[command(flatten)]
    pub globals: GlobalOptions,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Sign in
    Login,
    /// Sign out
    Logout,
    /// Show who you're signed in as
    Whoami,
    /// Link this directory to an application
    Link,
    /// Remove the directory link
    Unlink,
    /// Create an application and link this directory
    Init(apps::CreateArgs),
    /// Deploy the linked application
    Deploy(deploy::DeployArgs),
    /// Show the application's logs
    Logs(logs::LogsArgs),
    /// Open the application in the browser
    Open,
    /// Show how to use Fetan, written for coding agents
    Guide(guide::GuideArgs),
    /// Update the Fetan CLI to the latest version
    Upgrade(upgrade::UpgradeArgs),
    /// Open an interactive shell or run a command (`-- <cmd...>`) in a running workload
    #[command(alias = "exec")]
    Ssh(ssh::SshArgs),
    /// Run a local command with the application's environment
    Run(run::RunArgs),
    /// Push a local Docker image to the Fetan registry (repository[:tag])
    Push(push::PushArgs),
    /// Manage applications
    #[command(subcommand)]
    Apps(apps::Command),
    /// Find Git accounts, repositories and branches
    #[command(subcommand)]
    Integrations(integrations::Command),
    /// Manage deployments
    #[command(subcommand)]
    Deployments(deployments::Command),
    /// Manage environment variables
    #[command(subcommand)]
    Env(env::Command),
    /// Manage domains
    #[command(subcommand)]
    Domains(domains::Command),
    /// Manage application connections
    #[command(subcommand)]
    Connections(connections::Command),
    /// Manage databases
    #[command(subcommand)]
    Db(db::Command),
    /// Manage cron jobs
    #[command(subcommand)]
    Cron(cron::Command),
    /// Manage volumes
    #[command(subcommand)]
    Volumes(volumes::Command),
    /// Manage the container registry
    #[command(subcommand)]
    Registry(registry::Command),
    /// Manage object storage buckets, objects, and keys
    #[command(subcommand)]
    Storage(storage::Command),
    /// Manage the AI Gateway
    #[command(subcommand)]
    Ai(ai::Command),
    /// Manage Pulse realtime apps
    #[command(subcommand)]
    Pulse(pulse::Command),
    /// Manage domains and DNS records
    #[command(subcommand)]
    Dns(dns::Command),
    /// Manage CI and organization API tokens
    #[command(subcommand)]
    Tokens(tokens::Command),
}

impl Command {
    pub async fn run(self, ctx: &Context) -> Result<()> {
        match self {
            Self::Login => account::login(ctx).await,
            Self::Logout => account::logout(ctx).await,
            Self::Whoami => account::whoami(ctx).await,
            Self::Link => link::link(ctx).await,
            Self::Unlink => link::unlink(ctx),
            Self::Init(args) => link::init(ctx, args).await,
            Self::Deploy(args) => deploy::deploy(ctx, args).await,
            Self::Logs(args) => logs::logs(ctx, args).await,
            Self::Open => open::open(ctx).await,
            Self::Guide(args) => guide::guide(ctx, &args),
            Self::Upgrade(args) => upgrade::upgrade(ctx, args).await,
            Self::Ssh(args) => ssh::ssh(ctx, args).await,
            Self::Run(args) => run::run(ctx, args).await,
            Self::Push(args) => push::push(ctx, args).await,
            Self::Integrations(command) => command.run(ctx).await,
            Self::Apps(command) => command.run(ctx).await,
            Self::Deployments(command) => command.run(ctx).await,
            Self::Env(command) => command.run(ctx).await,
            Self::Domains(command) => command.run(ctx).await,
            Self::Connections(command) => command.run(ctx).await,
            Self::Db(command) => command.run(ctx).await,
            Self::Cron(command) => command.run(ctx).await,
            Self::Volumes(command) => command.run(ctx).await,
            Self::Registry(command) => command.run(ctx).await,
            Self::Storage(command) => command.run(ctx).await,
            Self::Ai(command) => command.run(ctx).await,
            Self::Pulse(command) => command.run(ctx).await,
            Self::Dns(command) => command.run(ctx).await,
            Self::Tokens(command) => command.run(ctx).await,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, Ordering};

    use clap::{CommandFactory, ValueEnum};
    use serde_json::{Value, json};

    use super::*;
    use crate::api::ApiClient;
    use crate::config::Store;
    use crate::error::to_json;
    use crate::test_server::{Reply, TestServer};

    fn parse(line: &str) -> Cli {
        let args = shell_words::split(line).unwrap();
        Cli::try_parse_from(["fetan".to_owned()].into_iter().chain(args))
            .unwrap_or_else(|err| panic!("{line}: {err}"))
    }

    fn service_app(id: &str, name: &str, source: Value) -> Value {
        json!({
            "id": id,
            "name": name,
            "region_id": "reg_1",
            "status": "active",
            "workloads": [],
            "application": { "type": "service", "source": source },
        })
    }

    /// Runs a command against a server, signed in and with a team.
    async fn run(server: &TestServer, dir: &Path, line: &str) -> Result<()> {
        let Cli { globals, command } = parse(line);
        let ctx = Context {
            globals: GlobalOptions {
                team: Some("team_1".to_owned()),
                ..globals
            },
            store: Store {
                config_dir: dir.join(".fetan/config"),
                cwd: dir.to_owned(),
                env_token: Some("tok_1".to_owned()),
            },
            api: ApiClient::new(&server.url("/v1"))?,
        };
        command.run(&ctx).await
    }

    #[test]
    fn takes_global_options_anywhere_but_in_a_passed_command() {
        Cli::command().debug_assert();
        for line in [
            "--json -y --app web apps ls",
            "apps --json ls -y --app web",
            "logs --json -y --app web",
            "ssh --app web --json -y -- ls",
        ] {
            let globals = parse(line).globals;
            assert!(globals.json && globals.yes, "{line}");
            assert_eq!(globals.app.as_deref(), Some("web"));
        }
        for line in ["run npm test --json -y", "ssh -- npm test --json -y"] {
            let globals = parse(line).globals;
            assert!(!globals.json && !globals.yes, "{line}");
        }
    }

    #[test]
    fn teaches_agents_only_commands_that_exist() {
        for topic in guide::Topic::value_variants() {
            let commands = topic
                .text()
                .split(['`', '\n', '|'])
                .map(|code| {
                    code.trim()
                        .trim_start_matches("key=$(")
                        .trim_end_matches(')')
                })
                .filter(|code| code.starts_with("fetan "));
            for command in commands {
                let command = command.split(" #").next().unwrap();
                parse(command.trim_start_matches("fetan "));
            }
        }
    }

    #[tokio::test]
    async fn creates_an_application_with_the_defaults_of_the_plan() {
        let server = TestServer::start(|request| match &*request.target {
            "/v1/regions" => Reply::json(
                200,
                json!([{ "id": "reg_1", "code": "fra", "name": "Frankfurt", "status": "active" }]),
            ),
            _ => Reply::json(200, json!({ "id": "app_1", "name": "demo", "url":"https://demo.fetan.app", "deploymentId": null })),
        })
        .await;
        let dir = tempfile::tempdir().unwrap();
        let line = "apps create --name demo --region fra --image localhost:5000/org/demo:v1 --port 8080 --no-deploy";
        run(&server, dir.path(), line).await.unwrap();

        let body = server.requests()[1].json();
        assert_eq!(body["source"]["image"], "localhost:5000/org/demo");
        assert_eq!(body["source"]["tag"], "v1");
        assert_eq!(body["deploy"], false);
        assert_eq!(body["workload"].get("minReplicas"), None);
    }

    #[tokio::test]
    async fn initializes_archives_with_the_requested_builder_and_hostname() {
        for (args, expected) in [
            ("", json!({"type":"fetanbuild"})),
            (
                "--dockerfile Dockerfile --target api",
                json!({"type":"dockerfile","path":"Dockerfile","target":"api"}),
            ),
        ] {
            let server = TestServer::start(|req| match req.target.as_str() {
                "/v1/regions" => Reply::json(200, json!([{"id":"reg_1","code":"fra","name":"Frankfurt","status":"active"}])),
                "/v1/applications/preflight" => Reply::json(200,json!({"available":true})),
                "/v1/uploads" => Reply::json(200, json!({"url":format!("http://{}/archive",req.headers["host"]),"object":"source.zip","headers":{}})),
                "/archive" => Reply::new(200, ""),
                "/v1/applications" => Reply::json(200,json!({"id":"app_1","name":"demo","url":"https://demo.fetan.app","deploymentId":"dep_1"})),
                other => panic!("Unexpected request {other}")
            }).await;
            let dir = tempfile::tempdir().unwrap();
            fs::write(dir.path().join("Dockerfile"), "FROM scratch AS api").unwrap();
            run(
                &server,
                dir.path(),
                &format!("init --name demo --subdomain demo --region fra --json {args}"),
            )
            .await
            .unwrap();
            assert_eq!(
                server.requests()[1].json(),
                json!({"name":"demo","subdomain":"demo","type":"service"})
            );
            let body = server.requests()[4].json();
            assert_eq!(body["source"]["build"]["builder"], expected);
            assert_eq!(body["subdomain"], "demo");
            let project: Value =
                serde_json::from_slice(&fs::read(dir.path().join(".fetan/project.json")).unwrap())
                    .unwrap();
            assert_eq!(project["applicationId"], "app_1");
        }
    }

    #[tokio::test]
    async fn checks_names_before_archiving_and_shares_parallel_uploads() {
        use std::sync::atomic::AtomicUsize;
        let size = AtomicUsize::new(0);
        let expired = std::sync::Arc::new(AtomicBool::new(false));
        let missing = expired.clone();
        let server = TestServer::start(move |req| match req.target.as_str() {
            "/v1/regions" => Reply::json(200, json!([{"id":"reg_1","code":"fra","name":"Frankfurt","status":"active"}])),
            "/v1/applications/preflight" if req.json()["name"] == "taken" => Reply::json(409,json!({"message":"That name is already taken."})),
            "/v1/applications/preflight" => Reply::json(200,json!({"available":true})),
            "/v1/uploads" => Reply::json(200, json!({"url":format!("http://{}/archive",req.headers["host"]),"object":"archives/team_1/arc_1.zip","headers":{}})),
            "/archive" => {
                size.store(req.body.len(),Ordering::Relaxed);
                Reply::new(200,"")
            }
            query if query.starts_with("/v1/uploads?") && missing.load(Ordering::Relaxed) => Reply::json(200,json!({"size":null})),
            query if query.starts_with("/v1/uploads?regionId=reg_1&object=archives%2Fteam_1%2Farc_1.zip") => Reply::json(200,json!({"size":size.load(Ordering::Relaxed)})),
            "/v1/applications" => Reply::json(200,json!({"id":"app_1","name":req.json()["name"],"url":null,"deploymentId":null})),
            other => panic!("Unexpected request {other}"),
        }).await;
        let dir = tempfile::tempdir().unwrap();
        let create = async |name: &str| {
            run(
                &server,
                dir.path(),
                &format!("apps create --name {name} --region fra --json"),
            )
            .await
        };
        let error = create("taken").await.unwrap_err();
        assert!(error.to_string().contains("already taken"), "{error}");
        assert_eq!(server.requests().len(), 2);
        fs::write(dir.path().join("main"), "first").unwrap();
        tokio::try_join!(create("api"), create("web"), create("jobs"), create("cron")).unwrap();
        let uploads = || {
            server
                .requests()
                .iter()
                .filter(|req| req.method == "PUT")
                .count()
        };
        assert_eq!(uploads(), 1);
        fs::write(dir.path().join("main"), "other").unwrap();
        create("changed").await.unwrap();
        assert_eq!(uploads(), 2);
        expired.store(true, Ordering::Relaxed);
        create("expired").await.unwrap();
        assert_eq!(uploads(), 3);
    }

    #[tokio::test]
    async fn source_wait_tracks_the_patch_and_reports_its_replacement() {
        for status in ["live", "canceled"] {
            let server = TestServer::start(move |req| match (req.method.as_str(), req.target.as_str()) {
                ("GET","/v1/applications/app_1") => Reply::json(200, service_app("app_1", "demo", json!({"type":"image"}))),
                ("PATCH","/v1/applications/app_1") => Reply::json(200,json!({"deploymentId":"dep_1"})),
                ("GET","/v1/deployments/dep_1") => Reply::json(200,json!({"id":"dep_1","status":status,
                    "cancellation": (status=="canceled").then(||json!({"cause":"replacement","replacement":{"id":"dep_2","trigger":"push","commit":{"sha":"abc123456","branch":"main"}}}))})),
                ("GET","/v1/applications/app_1/instances") => Reply::json(200,json!([{"status":"running"}])),
                other => panic!("Unexpected request {other:?}"),
            }).await;
            let dir = tempfile::tempdir().unwrap();
            let result = run(
                &server,
                dir.path(),
                "apps source app_1 --image nginx --wait --json",
            )
            .await;
            if status == "live" {
                result.unwrap();
                assert_eq!(server.requests().len(), 4);
            } else {
                let error = to_json(&result.unwrap_err());
                assert_eq!(error["error"]["deploymentId"], "dep_1");
                assert_eq!(error["error"]["cancellation"]["replacement"]["id"], "dep_2");
                assert!(
                    error["error"]["message"]
                        .as_str()
                        .unwrap()
                        .contains("dep_2 · push · main@abc1234")
                );
            }
        }
    }

    #[tokio::test]
    async fn switches_source_and_keeps_the_build_settings() {
        let build = json!({"command":"make","builder":{"type":"dockerfile","path":"Dockerfile"}});
        let git = json!({
            "type":"git","provider":"github","installation_id":"inst_1","repository":"acme/shop",
            "branch":"main","root_dir":"api","auto_deploy":true,"watch_paths":[],"build":build,
        });
        let mut staged = git.clone();
        staged["build"]["builder"]["target"] = "web".into();
        let mut watched = git.clone();
        watched["watch_paths"] = json!(["src/**", "shared/**"]);
        let image =
            json!({"type":"image","image":"ghcr.io/acme/shop","tag":"1","credential_id":"cred_1"});
        for (args, current, expected, deploy) in [
            (
                "--image nginx:2",
                &git,
                json!({"type":"image","image":"nginx","tag":"2"}),
                true,
            ),
            (
                "--image ghcr.io/acme/shop:2",
                &image,
                json!({"type":"image","image":"ghcr.io/acme/shop","tag":"2","credential_id":"cred_1"}),
                true,
            ),
            (
                "--dir .",
                &git,
                json!({"type":"archive","object":"source.zip","filename":"source.zip","root_dir":"api","build":build}),
                true,
            ),
            (
                "--dir . --no-deploy",
                &image,
                json!({"type":"archive","object":"source.zip","filename":"source.zip","root_dir":"","build":{"command":"","builder":{"type":"fetanbuild"}}}),
                false,
            ),
            ("--dockerfile Dockerfile --target web", &git, staged, true),
            (
                "--watch src/** --watch shared/**",
                &git,
                watched.clone(),
                false,
            ),
            ("--clear-watch", &watched, git.clone(), false),
        ] {
            let app = service_app("app_1", "demo", current.clone());
            let server = TestServer::start(move |req| match (req.method.as_str(), req.target.as_str()) {
                ("GET", "/v1/applications/app_1") => Reply::json(200, app.clone()),
                ("POST", "/v1/uploads") => Reply::json(200, json!({"url":format!("http://{}/archive",req.headers["host"]),"object":"source.zip","headers":{}})),
                ("PUT", "/archive") => Reply::new(200, ""),
                ("PATCH", "/v1/applications/app_1") => Reply::json(200, json!({"id":"app_1","name":"demo","deploymentId":null,"buildId":null})),
                other => panic!("Unexpected request {other:?}"),
            })
            .await;
            let dir = tempfile::tempdir().unwrap();
            fs::write(dir.path().join("Dockerfile"), "FROM scratch").unwrap();
            let args = args.replace("--dir .", &format!("--dir '{}'", dir.path().display()));
            run(&server, dir.path(), &format!("apps source app_1 {args}"))
                .await
                .unwrap();
            let body = server.requests().last().unwrap().json();
            assert_eq!(body, json!({ "source": expected, "deploy": deploy }));
        }
    }

    #[tokio::test]
    async fn rename_preserves_the_previous_hostname_unless_confirmed() {
        let dir = tempfile::tempdir().unwrap();
        for (flags, reclaim, drop_old) in [
            ("", false, false),
            ("--drop-old", false, true),
            ("--reclaim", true, false),
            ("--reclaim --drop-old", true, true),
        ] {
            let server = TestServer::start(|req| {
                assert_eq!(req.method, "PATCH");
                assert_eq!(req.target, "/v1/applications/app_1/domains/generated");
                Reply::json(200, json!({"hostname":"next.fetan.app"}))
            })
            .await;
            let cmd = format!("domains rename next --app app_1 --json {flags}");
            if !flags.is_empty() && !std::io::IsTerminal::is_terminal(&std::io::stdin()) {
                let err = run(&server, dir.path(), &cmd).await.unwrap_err();
                assert_eq!(to_json(&err)["error"]["code"], "confirmation_required");
                assert!(server.requests().is_empty());
            }
            run(&server, dir.path(), &format!("{cmd} --yes"))
                .await
                .unwrap();
            assert_eq!(
                server.requests()[0].json(),
                json!({"subdomain":"next","reclaim":reclaim,"dropOld":drop_old})
            );
        }
    }

    #[tokio::test]
    async fn connects_a_database_without_fetching_its_credentials() {
        let server = TestServer::start(|req| match (req.method.as_str(), req.target.as_str()) {
            ("GET", "/v1/databases?search=main&limit=100") => Reply::json(200, json!({"items":[{"id":"db_2","name":"main-old"},{"id":"db_1","name":"main"}]})),
            ("GET", "/v1/applications/app_1/connections") => Reply::json(200, json!([{"id":"conn_1","target":{"name":"main","kind":"database"},"variable":"DATABASE_URL"}])),
            ("POST", "/v1/applications/app_1/connections") | ("DELETE","/v1/applications/app_1/connections/conn_1") => Reply::json(200,json!({"id":"conn_1","name":"main"})),
            other => panic!("Unexpected request {other:?}"),
        }).await;
        let dir = tempfile::tempdir().unwrap();
        for command in ["add main", "ls", "rm main --yes"] {
            run(
                &server,
                dir.path(),
                &format!("connections {command} --app app_1 --json"),
            )
            .await
            .unwrap();
        }
        let body = server.requests()[1].json();
        assert_eq!(body, json!({"targetId":"db_1","prefix":"DATABASE"}));
    }

    async fn git_server(source: Value, other_provider: &'static str) -> TestServer {
        TestServer::start(move |req| {
            assert_eq!(req.headers["fetan-team"], "team_1");
            let path = req.target.as_str();
            if req.method == "PATCH" && path.starts_with("/v1/applications/app_") {
                return Reply::json(200, json!({ "deploymentId": null }));
            }
            assert_eq!(req.method, "GET");
            let body = match path {
                "/v1/git/installations" => json!([
                    { "id": "inst_org", "provider": "github", "account_type": "organization", "account_login": "acme" },
                    { "id": "inst_other", "provider": other_provider, "account_type": "user", "account_login": "alice" },
                ]),
                "/v1/git/installations/inst_org/repositories"
                | "/v1/git/installations/inst_org/repositories?search=acme%2Fmissing" => json!([]),
                "/v1/git/installations/inst_org/repositories?search=acme%2Fshop" => json!([
                    { "full_name": "acme/shop", "private": true, "default_branch": "main" }
                ]),
                "/v1/git/installations/inst_org/branches?repository=acme%2Fshop" => json!([
                    { "name": "main", "default": true },
                    { "name": "release", "default": false },
                    { "name": "stable", "default": false }
                ]),
                path if path.starts_with("/v1/applications?search=") => {
                    let name = path.split_once('=').unwrap().1.split('&').next().unwrap();
                    json!({ "items": [{ "id": format!("app_{name}"), "name": name }] })
                }
                path if path.starts_with("/v1/applications/app_") => {
                    let id = path.rsplit('/').next().unwrap();
                    service_app(id, id, source.clone())
                }
                _ => panic!("unexpected {path}"),
            };
            Reply::json(200, body)
        }).await
    }

    #[tokio::test]
    async fn switches_five_services_to_the_org_repository() {
        let archive = json!({
            "type": "archive", "root_dir": "old", "object": "archive.zip",
            "build": { "command": "make", "builder": { "type": "dockerfile", "path": "deploy/Dockerfile" } },
        });
        let server = git_server(archive, "github").await;
        let dir = tempfile::tempdir().unwrap();
        for command in [
            "integrations ls --json",
            "integrations repos --installation inst_org --json",
            "integrations repos --installation inst_org --search acme/shop --json",
            "integrations branches --installation inst_org --repository acme/shop --json",
        ] {
            run(&server, dir.path(), command).await.unwrap();
        }
        let services = ["backend", "web", "worker", "cron", "mail"];
        for name in services {
            let cmd = format!(
                "apps source {name} --git acme/shop --root / --target {name} --branch release --watch apps/{name}/** --watch shared/** --json"
            );
            run(&server, dir.path(), &cmd).await.unwrap();
        }
        for (args, expected) in [
            (
                "backend --git acme/shop --installation inst_org --branch missing",
                "Branch missing",
            ),
            ("backend --git acme/missing", "Repository acme/missing"),
        ] {
            let err = run(&server, dir.path(), &format!("apps source {args} --json"))
                .await
                .unwrap_err();
            assert!(err.to_string().contains(expected));
        }

        let requests = server.requests();
        let writes: Vec<_> = requests.iter().filter(|req| req.method != "GET").collect();
        assert_eq!(writes.len(), services.len());
        for (req, name) in writes.iter().zip(services) {
            assert_eq!(req.method, "PATCH");
            assert_eq!(req.target, format!("/v1/applications/app_{name}"));
            assert_eq!(
                req.json(),
                json!({
                    "deploy": true,
                    "source": {
                        "type": "git", "installation_id": "inst_org", "provider": "github",
                        "repository": "acme/shop", "branch": "release",
                        "auto_deploy": true, "watch_paths": [format!("apps/{name}/**"), "shared/**"], "root_dir": "",
                        "build": { "command": "make", "builder": { "type": "dockerfile", "path": "deploy/Dockerfile", "target": name } },
                    },
                })
            );
        }
    }

    #[tokio::test]
    async fn git_source_requires_an_unambiguous_account_and_keeps_watch_settings() {
        let git = json!({
            "type": "git", "provider": "github", "installation_id": "inst_org",
            "repository": "acme/shop", "branch": "stable", "auto_deploy": false,
            "watch_paths": ["src/**"], "root_dir": "api",
            "build": { "command": "", "builder": { "type": "fetanbuild" } },
        });
        let server = git_server(git, "gitlab").await;
        let dir = tempfile::tempdir().unwrap();
        let cmd = "apps source app_1 --git acme/shop --target web --no-deploy --json";
        let err = run(&server, dir.path(), cmd).await.unwrap_err();
        assert!(err.to_string().contains("--installation"));
        assert_eq!(server.requests().len(), 2);

        run(
            &server,
            dir.path(),
            &format!("{cmd} --installation inst_org"),
        )
        .await
        .unwrap();
        let body = server.requests().last().unwrap().json();
        assert_eq!(body["deploy"], false);
        assert_eq!(body["source"]["auto_deploy"], false);
        assert_eq!(body["source"]["watch_paths"], json!(["src/**"]));
        assert_eq!(body["source"]["branch"], "stable");
        assert_eq!(body["source"]["root_dir"], "api");
        assert_eq!(body["source"]["build"]["builder"]["path"], "Dockerfile");
    }

    #[tokio::test]
    async fn status_distinguishes_a_dropped_connection_from_an_http_response() {
        let server = TestServer::start(|_| Reply::hang_up()).await;
        let dir = tempfile::tempdir().unwrap();
        let error = run(&server, dir.path(), "apps status --app api --json")
            .await
            .unwrap_err();
        let output = to_json(&error);
        assert_eq!(output["error"]["code"], "unreachable");
        assert!(output["error"].get("status").is_none());
        let calls = server.requests();
        assert_eq!(calls.len(), 2);
        assert!(calls.iter().all(
            |req| req.method == "GET" && req.target == "/v1/applications?search=api&limit=100"
        ));
    }

    #[tokio::test]
    async fn app_status_retries_only_the_failed_read_once_and_preserves_errors() {
        let mut app = service_app("app_1", "api", json!({ "type": "git" }));
        app["application"]["last_skipped_push"] = json!({
            "reason": "watch_paths",
            "branch": "main",
            "sha": "abc",
            "received_at": "2027-01-01T00:00:00Z",
        });
        for (status, expected_code, expected_attempts) in [
            (200, None, 2),
            (503, Some("gateway_error"), 2),
            (403, Some("api_error"), 1),
        ] {
            let first = AtomicBool::new(true);
            let app = app.clone();
            let server = TestServer::start(move |req| match req.target.as_str() {
                "/v1/applications/app_1" => Reply::json(200, app.clone()),
                "/v1/applications/app_1/instances"
                    if status == 200 && first.swap(false, Ordering::Relaxed) =>
                {
                    Reply::new(502, "")
                }
                "/v1/applications/app_1/instances" => Reply::json(status, json!([])),
                _ => panic!("unexpected {}", req.target),
            })
            .await;
            let dir = tempfile::tempdir().unwrap();
            let result = run(&server, dir.path(), "apps status --app app_1").await;
            match expected_code {
                None => result.unwrap(),
                Some(code) => {
                    let err = to_json(&result.unwrap_err());
                    assert_eq!(err["error"]["status"], status);
                    assert_eq!(err["error"]["code"], code);
                }
            }
            let calls = server.requests();
            assert_eq!(
                calls
                    .iter()
                    .filter(|r| r.target.ends_with("/instances"))
                    .count(),
                expected_attempts
            );
            assert!(calls.iter().all(|req| req.method == "GET"));
            assert!(calls.iter().filter(|r| r.target.ends_with("app_1")).count() <= 1);
        }
    }

    #[tokio::test]
    async fn transient_gateway_errors_only_retry_status_reads() {
        for fail_start in [true, false] {
            let first = AtomicBool::new(true);
            let app = service_app("app_1", "demo", json!({ "type": "image" }));
            let server = TestServer::start(move |req| match req.target.as_str() {
                "/v1/applications/app_1" => Reply::json(200, app.clone()),
                "/v1/applications/app_1/deployments" if fail_start => Reply::new(502, ""),
                "/v1/applications/app_1/deployments" => Reply::json(200, json!({"id":"dep_1"})),
                "/v1/deployments/dep_1" if first.swap(false, Ordering::Relaxed) => {
                    Reply::new(502, "")
                }
                "/v1/deployments/dep_1" => Reply::json(
                    200,
                    json!({"id":"dep_1","status":"failed","error":"Build failed"}),
                ),
                path => panic!("unexpected request {path}"),
            })
            .await;
            let dir = tempfile::tempdir().unwrap();
            let error = run(&server, dir.path(), "deploy --app app_1 --json")
                .await
                .unwrap_err();
            let requests = server.requests();
            assert_eq!(requests.iter().filter(|r| r.method == "POST").count(), 1);
            if fail_start {
                assert_eq!(requests.len(), 2);
                assert!(error.to_string().contains("deployments ls"));
            } else {
                assert_eq!(requests.len(), 4);
                let output = to_json(&error);
                assert_eq!(output["error"]["deploymentId"], "dep_1");
                assert_eq!(output["error"]["code"], "deployment_failed");
                assert!(
                    output["error"]["message"]
                        .as_str()
                        .unwrap()
                        .contains("Build failed")
                );
            }
        }
    }

    #[tokio::test]
    async fn copies_files_without_sending_credentials_to_the_storage_server() {
        let server = TestServer::start(|request| {
            let origin = format!("http://{}", request.headers["host"]);
            match &*request.target {
                "/v1/storage/buckets?limit=100" => Reply::json(
                    200,
                    json!({ "items": [{ "id": "bkt_1", "name": "media" }], "nextCursor": null }),
                ),
                "/v1/storage/buckets/bkt_1/objects/upload" => Reply::json(
                    200,
                    json!({
                        "stored": false,
                        "url": format!("{origin}/put"),
                        "headers": { "x-signed": "yes" },
                    }),
                ),
                "/v1/storage/buckets/bkt_1/objects/download" => {
                    Reply::json(200, json!({ "url": format!("{origin}/get") }))
                }
                "/get" => Reply::new(200, "downloaded"),
                _ => Reply::new(200, ""),
            }
        })
        .await;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("file.txt");
        let path = file.to_str().unwrap();
        fs::write(&file, "uploaded").unwrap();

        let upload = format!("storage cp '{path}' fetan://media/dir/file.txt --json");
        run(&server, dir.path(), &upload).await.unwrap();
        let download = format!("storage cp media:dir/file.txt '{path}' --json");
        run(&server, dir.path(), &download).await.unwrap();

        assert_eq!(fs::read_to_string(&file).unwrap(), "downloaded");
        let requests = server.requests();
        assert_eq!(
            requests[1].json(),
            json!({ "key": "dir/file.txt", "content_type": "text/plain", "size": 8 })
        );
        assert_eq!(requests[2].target, "/put");
        assert_eq!(requests[2].body, b"uploaded");
        assert_eq!(requests[2].headers["x-signed"], "yes");
        for request in [&requests[2], &requests[5]] {
            assert!(!request.headers.contains_key("authorization"));
            assert!(!request.headers.contains_key("fetan-team"));
        }
    }
}
