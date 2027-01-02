use anyhow::Result;
use clap::{Args, Subcommand, value_parser};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::api::{Build, Page};
use crate::context::Context;
use crate::output::{or_dash, print_fields};

#[derive(Debug, Subcommand)]
pub enum Command {
    /// List deployments
    Ls(ListArgs),
    /// Show a deployment
    Get {
        /// Deployment id
        id: String,
    },
    /// Roll back to a deployment
    Rollback {
        /// Deployment id
        id: String,
    },
    /// Cancel a deployment
    Cancel {
        /// Deployment id
        id: String,
    },
}

#[derive(Debug, Args, Serialize)]
pub struct ListArgs {
    /// Number of deployments
    #[arg(short = 'n', long, default_value = "20", value_parser = value_parser!(u8).range(1..=100))]
    limit: u8,
    /// Filter by status
    #[arg(long)]
    status: Option<String>,
    /// Filter by branch
    #[arg(long)]
    branch: Option<String>,
}

#[derive(Deserialize)]
struct Deployment {
    id: String,
    status: String,
    trigger: String,
    commit_sha: Option<String>,
    commit_branch: Option<String>,
    created_at: String,
}

#[derive(Deserialize)]
struct DeploymentDetails {
    #[serde(flatten)]
    deployment: Deployment,
    url: Option<String>,
    error: Option<String>,
    cancellation: Option<crate::api::Cancellation>,
    build: Option<Build>,
}

impl Command {
    pub async fn run(self, ctx: &Context) -> Result<()> {
        match self {
            Self::Ls(args) => list(ctx, args).await,
            Self::Get { id } => get(ctx, &id).await,
            Self::Rollback { id } => rollback(ctx, &id).await,
            Self::Cancel { id } => cancel(ctx, &id).await,
        }
    }
}

async fn list(ctx: &Context, args: ListArgs) -> Result<()> {
    let app = ctx.app(None).await?;
    let page: Page<Value> = app
        .api
        .get(&["applications", &app.id, "deployments"], args)
        .await?;
    ctx.list(
        page.items,
        "No deployments yet. Run `fetan deploy`.",
        ["ID", "STATUS", "TRIGGER", "BRANCH", "COMMIT", "CREATED"],
        |deployment: Deployment| {
            let commit = deployment.commit_sha.map(|mut sha| {
                sha.truncate(7);
                sha
            });
            [
                deployment.id,
                deployment.status,
                deployment.trigger,
                or_dash(deployment.commit_branch),
                or_dash(commit),
                deployment.created_at,
            ]
        },
    )
}

async fn get(ctx: &Context, id: &str) -> Result<()> {
    let api = ctx.team().await?;
    let response = api.get(&["deployments", id], ()).await?;
    ctx.show(response, |details: DeploymentDetails| {
        let deployment = details.deployment;
        print_fields([
            ("id", deployment.id),
            ("status", deployment.status),
            ("trigger", deployment.trigger),
            ("branch", or_dash(deployment.commit_branch)),
            ("commit", or_dash(deployment.commit_sha)),
            ("url", or_dash(details.url)),
            ("build", or_dash(details.build.map(|build| build.id))),
            (
                "error",
                or_dash(
                    details
                        .cancellation
                        .map(|c| c.to_string())
                        .or(details.error),
                ),
            ),
            ("created", deployment.created_at),
        ])
    })
}

async fn rollback(ctx: &Context, id: &str) -> Result<()> {
    #[derive(Deserialize)]
    struct Created {
        id: String,
    }

    let api = ctx.team().await?;
    ctx.confirm(format!("Roll back to deployment {id}?"))?;
    let response = api.post(&["deployments", id, "rollback"], ()).await?;
    ctx.show(response, |deployment: Created| {
        println!("Rolled back (deployment {}).", deployment.id);
        Ok(())
    })
}

async fn cancel(ctx: &Context, id: &str) -> Result<()> {
    let api = ctx.team().await?;
    let response: Value = api.post(&["deployments", id, "cancel"], ()).await?;
    ctx.report(response, format!("Deployment {id} canceled."))
}
