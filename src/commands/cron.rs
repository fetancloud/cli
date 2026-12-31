use anyhow::{Context as _, Result, ensure};
use clap::{Args, Subcommand, value_parser};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::api::{Named, Page, find};
use crate::commands::SIZES;
use crate::commands::logs::{DisplayArgs, LogFilters, print_logs};
use crate::context::{AppScope, Context};
use crate::output::{or_dash, yes_no};

#[derive(Debug, Subcommand)]
pub enum Command {
    /// List cron jobs
    Ls,
    /// Create a cron job
    Create(CreateArgs),
    /// Enable a cron job
    Enable {
        /// Cron job id or name
        id: String,
    },
    /// Disable a cron job
    Disable {
        /// Cron job id or name
        id: String,
    },
    /// Delete a cron job
    Rm {
        /// Cron job id or name
        id: String,
    },
    /// Trigger a cron job immediately
    Run {
        /// Cron job id or name
        id: String,
    },
    /// List cron job runs
    Runs {
        /// Cron job id or name
        id: Option<String>,
        /// Number of runs
        #[arg(short = 'n', long, default_value = "20", value_parser = value_parser!(u8).range(1..=100))]
        limit: u8,
    },
    /// Show logs for a cron run
    Logs {
        /// Cron run id
        run_id: String,
        #[command(flatten)]
        display: DisplayArgs,
    },
}

#[derive(Debug, Args)]
pub struct CreateArgs {
    /// Job name
    #[arg(long)]
    name: String,
    /// Cron expression
    #[arg(long)]
    schedule: String,
    /// Command to run
    #[arg(long)]
    command: String,
    /// IANA timezone
    #[arg(long, default_value = "UTC")]
    timezone: String,
    /// Instance size
    #[arg(long, default_value = "micro", value_parser = SIZES)]
    size: String,
    /// Create the job disabled
    #[arg(long)]
    disabled: bool,
}

impl Command {
    pub async fn run(self, ctx: &Context) -> Result<()> {
        let app = ctx.app(None).await?;
        match self {
            Self::Ls => list(ctx, &app).await,
            Self::Create(args) => create(ctx, &app, args).await,
            Self::Enable { id } => set_enabled(ctx, &app, &id, "enable", "Enabled").await,
            Self::Disable { id } => set_enabled(ctx, &app, &id, "disable", "Disabled").await,
            Self::Rm { id } => remove(ctx, &app, &id).await,
            Self::Run { id } => trigger(ctx, &app, &id).await,
            Self::Runs { id, limit } => list_runs(ctx, &app, id, limit).await,
            Self::Logs { run_id, display } => {
                let filters = LogFilters {
                    source: Some("cron".to_owned()),
                    job_run_id: Some(run_id),
                    ..LogFilters::default()
                };
                print_logs(ctx, &app, filters, display).await
            }
        }
    }
}

async fn list(ctx: &Context, app: &AppScope) -> Result<()> {
    #[derive(Deserialize)]
    struct Job {
        id: String,
        name: String,
        schedule: String,
        timezone: String,
        enabled: bool,
        last_run: Option<LastRun>,
    }
    #[derive(Deserialize)]
    struct LastRun {
        status: String,
        started_at: Option<String>,
    }

    ctx.list(
        app.api.get(&["applications", &app.id, "cron"], ()).await?,
        "No cron jobs yet. Create one with `fetan cron create`.",
        ["ID", "NAME", "SCHEDULE", "TIMEZONE", "ENABLED", "LAST RUN"],
        |job: Job| {
            let last_run = job.last_run.map(|run| match run.started_at {
                Some(started_at) => format!("{} ({started_at})", run.status),
                None => run.status,
            });
            [
                job.id,
                job.name,
                job.schedule,
                job.timezone,
                yes_no(job.enabled),
                or_dash(last_run),
            ]
        },
    )
}

async fn create(ctx: &Context, app: &AppScope, args: CreateArgs) -> Result<()> {
    let command = shell_words::split(&args.command).context("--command has an unclosed quote")?;
    ensure!(!command.is_empty(), "--command can't be empty.");
    let body = json!({
        "name": args.name,
        "schedule": args.schedule,
        "timezone": args.timezone,
        "enabled": !args.disabled,
        "size": args.size,
        "spec": {
            "command": command,
            "ports": [],
            "restart": { "policy": "never" },
        },
    });
    let response = app
        .api
        .post(&["applications", &app.id, "cron"], body)
        .await?;
    ctx.show(response, |job: Named| {
        println!("Created cron job {} ({}).", job.name, job.id);
        Ok(())
    })
}

async fn find_job(app: &AppScope, id_or_name: &str) -> Result<Named> {
    let jobs: Vec<Value> = app.api.get(&["applications", &app.id, "cron"], ()).await?;
    find("Cron job", &jobs, id_or_name)
}

async fn set_enabled(
    ctx: &Context,
    app: &AppScope,
    id: &str,
    action: &str,
    done: &str,
) -> Result<()> {
    let job = find_job(app, id).await?;
    let response: Value = app
        .api
        .post(&["applications", &app.id, "cron", &job.id, action], ())
        .await?;
    ctx.report(response, format!("{done} {}.", job.name))
}

async fn remove(ctx: &Context, app: &AppScope, id: &str) -> Result<()> {
    let Named { id, name } = find_job(app, id).await?;
    ctx.confirm(format!("Delete cron job {name} ({id})?"))?;
    let _: Value = app
        .api
        .delete(&["applications", &app.id, "cron", &id])
        .await?;
    ctx.report(
        json!({ "deleted": true, "id": id, "name": name }),
        format!("Deleted {name}."),
    )
}

async fn trigger(ctx: &Context, app: &AppScope, id: &str) -> Result<()> {
    let job = find_job(app, id).await?;
    let response = app
        .api
        .post(
            &["applications", &app.id, "cron", &job.id, "run"],
            json!({}),
        )
        .await?;
    ctx.show(response, |run: Named| {
        println!("Triggered {} (run {}).", run.name, run.id);
        Ok(())
    })
}

async fn list_runs(ctx: &Context, app: &AppScope, id: Option<String>, limit: u8) -> Result<()> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Query {
        workload_id: Option<String>,
        limit: u8,
    }
    #[derive(Deserialize)]
    struct Run {
        id: String,
        trigger: String,
        status: String,
        name: String,
        started_at: Option<String>,
        finished_at: Option<String>,
        exit_code: Option<i32>,
    }

    let workload_id = match id {
        Some(id) => Some(find_job(app, &id).await?.id),
        None => None,
    };
    let page: Page<Value> = app
        .api
        .get(
            &["applications", &app.id, "cron", "runs"],
            Query { workload_id, limit },
        )
        .await?;
    ctx.list(
        page.items,
        "No cron runs yet.",
        [
            "ID", "NAME", "STATUS", "TRIGGER", "EXIT", "STARTED", "FINISHED",
        ],
        |run: Run| {
            [
                run.id,
                run.name,
                run.status,
                run.trigger,
                or_dash(run.exit_code),
                or_dash(run.started_at),
                or_dash(run.finished_at),
            ]
        },
    )
}
