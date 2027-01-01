use std::future::pending;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use clap::Args;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::time::{MissedTickBehavior, interval, sleep, timeout};

use crate::api::{Application, Deployment};
use crate::commands::apps::upload_source;
use crate::commands::logs::{LogEntry, LogFilters};
use crate::context::{AppScope, Context};
use crate::error::{ApiError, CliError, DeploymentContext};
use crate::sse::SseReader;
use reqwest::StatusCode;

#[derive(Debug, Args)]
pub struct DeployArgs {
    /// Directory to archive
    #[arg(long)]
    dir: Option<PathBuf>,
    /// Return immediately after starting
    #[arg(short, long)]
    detach: bool,
    /// Wait until an instance is running
    #[arg(short, long)]
    wait: bool,
    /// Commit sha (git apps)
    #[arg(long)]
    commit: Option<String>,
    /// Git branch (git apps)
    #[arg(long)]
    branch: Option<String>,
    /// Container image override (image apps)
    #[arg(long)]
    image: Option<String>,
    /// Disable build cache
    #[arg(long)]
    no_cache: bool,
}

pub async fn deploy(ctx: &Context, args: DeployArgs) -> Result<()> {
    let (detach, wait) = (args.detach, args.wait);
    let scope = ctx.app(None).await?;
    let app = scope.get().await?;
    let id = start(ctx, &scope, &app, args).await.with_context(|| {
        format!("Could not confirm deployment for {}. Check `fetan deployments ls --app {}` before retrying", app.name, app.id)
    })?;
    if detach {
        return ctx.report(json!({ "deploymentId": id, "applicationId": app.id }), &id);
    }

    ctx.note(format!("Deploying {} ({id})", app.name));
    let deployment =
        wait_until_live(ctx, &scope, &id)
            .await
            .with_context(|| DeploymentContext {
                id: id.clone(),
                stage: "rollout",
            })?;
    if wait {
        wait_for_instance(ctx, &scope, &app)
            .await
            .with_context(|| DeploymentContext {
                id: id.clone(),
                stage: "startup",
            })?;
    }
    let url = app.hostnames.url();
    ctx.report(
        json!({ "deployment": deployment, "url": url }),
        url.as_ref().unwrap_or(&format!("{} is live.", app.name)),
    )
}

/// Starts a deployment and returns its id.
async fn start(
    ctx: &Context,
    scope: &AppScope,
    app: &Application,
    args: DeployArgs,
) -> Result<String> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct NewDeployment {
        #[serde(skip_serializing_if = "Option::is_none")]
        commit_sha: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        commit_branch: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        image: Option<String>,
        use_cache: bool,
    }
    #[derive(Deserialize)]
    struct Created {
        id: String,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Updated {
        deployment_id: String,
    }

    let mut source = app.application.source.clone();
    if source["type"] == "archive" {
        let dir = args.dir.as_deref().unwrap_or(&ctx.store.cwd);
        source["object"] = upload_source(ctx, &scope.api, &app.region_id, dir)
            .await?
            .into();
        source["filename"] = "source.zip".into();
        let body = json!({ "source": source, "deploy": true });
        let updated: Updated = scope.api.patch(&["applications", &app.id], body).await?;
        return Ok(updated.deployment_id);
    }
    let body = NewDeployment {
        commit_sha: args.commit,
        commit_branch: args.branch,
        image: args.image,
        use_cache: !args.no_cache,
    };
    let created: Created = scope
        .api
        .post(&["applications", &app.id, "deployments"], body)
        .await?;
    Ok(created.id)
}

fn transient_gateway_error(err: &anyhow::Error) -> bool {
    matches!(
        err.downcast_ref::<ApiError>().map(|error| error.status),
        Some(
            StatusCode::BAD_GATEWAY | StatusCode::SERVICE_UNAVAILABLE | StatusCode::GATEWAY_TIMEOUT
        )
    )
}

/// Prints the build logs until the deployment is live.
async fn wait_until_live(ctx: &Context, scope: &AppScope, id: &str) -> Result<Value> {
    let mut poll = interval(Duration::from_millis(2500));
    poll.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut gateway_failures = 0;
    let mut build_id = None;
    let mut build_logs: Option<SseReader> = None;
    loop {
        let entry = tokio::select! {
            _ = poll.tick() => {
                // A gateway blip while reading status must never resubmit the deployment.
                let response: Value = match scope.api.get(&["deployments", id], ()).await {
                    Ok(response) => response,
                    Err(err) if gateway_failures < 2 && transient_gateway_error(&err) => {
                        gateway_failures += 1;
                        ctx.note(format!("Status temporarily unavailable for {id}. Checking again…"));
                        continue;
                    }
                    Err(err) => return Err(err.context(format!("Could not read status. Run `fetan deployments get {id}`"))),
                };
                gateway_failures = 0;
                let deployment = Deployment::deserialize(&response)?;
                match &*deployment.status {
                    "live" => return Ok(response),
                    status @ ("failed" | "canceled" | "superseded") => {
                        let message = deployment
                            .error
                            .unwrap_or_else(|| format!("Deployment {status}."));
                        bail!(CliError::DeploymentFailed(message));
                    }
                    _ => {}
                }
                let new_build = deployment.build.map(|build| build.id);
                if !ctx.globals.json && new_build.is_some() && new_build != build_id {
                    let filters = LogFilters::build(new_build.clone());
                    build_logs = noted(ctx, filters.tail(scope).await);
                    build_id = new_build;
                }
                continue;
            }
            entry = async {
                match &mut build_logs {
                    Some(logs) => logs.next::<LogEntry>().await,
                    None => pending().await,
                }
            } => entry,
        };
        match noted(ctx, entry).flatten() {
            Some(entry) => println!("{}", entry.line),
            None => build_logs = None,
        }
    }
}

/// Reports a failure to read logs, which doesn't stop the deployment.
fn noted<T>(ctx: &Context, result: Result<T>) -> Option<T> {
    result.map_err(|err| ctx.note(format!("{err:#}"))).ok()
}

async fn wait_for_instance(ctx: &Context, scope: &AppScope, app: &Application) -> Result<()> {
    #[derive(Deserialize)]
    struct Instance {
        status: String,
    }

    if !app.workloads.is_empty()
        && app
            .workloads
            .iter()
            .all(|workload| workload.min_replicas == 0)
    {
        ctx.note("Deployment is live (scales to zero when idle).");
        return Ok(());
    }
    ctx.note("Waiting for instance to be ready...");
    let running = async {
        loop {
            let instances: Vec<Instance> = scope
                .api
                .get(&["applications", &app.id, "instances"], ())
                .await?;
            if instances
                .iter()
                .any(|instance| instance.status == "running")
            {
                return Ok(());
            }
            sleep(Duration::from_secs(2)).await;
        }
    };
    timeout(Duration::from_secs(120), running).await.context(
        "Timed out waiting for a running instance. Check `fetan logs` and `fetan apps status`.",
    )?
}
