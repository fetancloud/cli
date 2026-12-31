use std::io::{self, Write};
use std::time::Duration;

use anyhow::{Context as _, Result};
use clap::{Args, value_parser};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;

use crate::api::Deployment;
use crate::context::{AppScope, Context};
use crate::output::print_json;
use crate::sse::SseReader;

#[derive(Debug, Args)]
pub struct LogsArgs {
    /// Application id or name
    #[arg(id = "application", value_name = "APP")]
    app: Option<String>,
    /// Show build logs for the latest deployment
    #[arg(long)]
    build: bool,
    #[command(flatten)]
    filters: LogFilters,
    #[command(flatten)]
    display: DisplayArgs,
}

#[derive(Debug, Default, Args, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogFilters {
    /// Where the logs come from
    #[arg(long, value_parser = ["runtime", "build", "cron"])]
    pub source: Option<String>,
    /// Filter by build id
    #[arg(long)]
    pub build_id: Option<String>,
    /// Filter by deployment id
    #[arg(long)]
    pub deployment_id: Option<String>,
    /// Filter by cron run id
    #[arg(long)]
    pub job_run_id: Option<String>,
    /// Filter by instance
    #[arg(long)]
    pub instance: Option<String>,
    /// Filter by output stream
    #[arg(long, value_parser = ["stdout", "stderr"])]
    pub stream: Option<String>,
    /// Filter by level
    #[arg(long, value_parser = ["debug", "info", "warn", "error"])]
    pub level: Option<String>,
    /// Start at an age such as 30m or 2h, or at an ISO time
    #[arg(long, value_parser = parse_time)]
    pub since: Option<String>,
    /// End at an age such as 30m or 2h, or at an ISO time
    #[arg(long, value_parser = parse_time)]
    pub until: Option<String>,
    /// Search log lines
    #[arg(long)]
    pub search: Option<String>,
}

#[derive(Debug, Args)]
pub struct DisplayArgs {
    /// Number of lines
    #[arg(short = 'n', long, default_value = "200", value_parser = value_parser!(u16).range(1..=1000))]
    limit: u16,
    /// Print timestamps
    #[arg(long)]
    timestamps: bool,
    /// Keep streaming new logs
    #[arg(short, long)]
    follow: bool,
}

#[derive(Deserialize)]
pub struct LogEntry {
    pub timestamp: String,
    pub line: String,
}

impl LogFilters {
    pub fn build(build_id: Option<String>) -> Self {
        Self {
            source: Some("build".to_owned()),
            build_id,
            ..Self::default()
        }
    }

    pub async fn tail(&self, app: &AppScope) -> Result<SseReader> {
        app.api
            .stream(&["applications", &app.id, "logs", "tail"], self)
            .await
    }
}

pub async fn logs(ctx: &Context, args: LogsArgs) -> Result<()> {
    let app = ctx.app_or_pick(args.app).await?;
    let mut filters = args.filters;
    if filters.build_id.is_some() || args.build {
        filters.source = Some("build".to_owned());
    }
    if filters.source.as_deref() == Some("build") && filters.build_id.is_none() {
        filters.build_id = Some(latest_build(&app).await?);
    }
    print_logs(ctx, &app, filters, args.display).await
}

async fn latest_build(scope: &AppScope) -> Result<String> {
    let app = scope.get().await?;
    let id = app
        .deployment
        .map(|deployment| deployment.id)
        .or(app.live_deployment_id)
        .context("This application has no deployments yet.")?;
    let deployment: Deployment = scope.api.get(&["deployments", &id], ()).await?;
    let build = deployment
        .build
        .with_context(|| format!("Deployment {id} has no build logs (image deploy)."))?;
    Ok(build.id)
}

pub async fn print_logs(
    ctx: &Context,
    app: &AppScope,
    mut filters: LogFilters,
    display: DisplayArgs,
) -> Result<()> {
    #[derive(Serialize)]
    struct Query<'a> {
        #[serde(flatten)]
        filters: &'a LogFilters,
        order: &'static str,
        limit: u16,
    }
    #[derive(Deserialize)]
    struct Logs {
        entries: Vec<Value>,
    }

    let query = Query {
        filters: &filters,
        order: "backward",
        limit: display.limit,
    };
    let Logs { mut entries } = app
        .api
        .get(&["applications", &app.id, "logs"], query)
        .await?;
    entries.reverse();
    if ctx.globals.json && !display.follow {
        return print_json(&entries);
    }
    if entries.is_empty() && !display.follow {
        ctx.note(if filters.source.as_deref() == Some("build") {
            "No build logs found."
        } else {
            "No logs found. For build output, run `fetan logs --build`."
        });
        return Ok(());
    }

    let print = |entry: Value| -> Result<()> {
        let mut stdout = io::stdout();
        if ctx.globals.json {
            writeln!(stdout, "{entry}")?;
            return Ok(());
        }
        let entry: LogEntry = serde_json::from_value(entry)?;
        if display.timestamps {
            write!(stdout, "{}  ", entry.timestamp)?;
        }
        writeln!(stdout, "{}", entry.line)?;
        Ok(())
    };
    if let Some(timestamp) = entries.last().and_then(|entry| entry["timestamp"].as_str()) {
        filters.since = Some(timestamp.to_owned());
    }
    entries.into_iter().try_for_each(print)?;
    if !display.follow {
        return Ok(());
    }
    let mut stream = filters.tail(app).await?;
    while let Some(entry) = stream.next().await? {
        print(entry)?;
    }
    Ok(())
}

/// Turns an age such as `30m` into the time it was then. The API reads any other format.
fn parse_time(value: &str) -> Result<String> {
    let unit = match value.chars().last() {
        Some('s') => 1,
        Some('m') => 60,
        Some('h') => 60 * 60,
        Some('d') => 24 * 60 * 60,
        _ => return Ok(value.to_owned()),
    };
    let amount: u32 = value[..value.len() - 1]
        .parse()
        .context("use an age such as 30m or 2h, or an ISO time")?;
    let time = OffsetDateTime::now_utc()
        .checked_sub((Duration::from_secs(unit) * amount).try_into()?)
        .context("that is too long ago")?;
    Ok(time.format(&Rfc3339)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_ages_into_times() {
        let hour_ago = OffsetDateTime::now_utc() - Duration::from_secs(60 * 60);
        let parsed = parse_time("1h").unwrap();
        assert_eq!(parsed[..13], hour_ago.format(&Rfc3339).unwrap()[..13]);
        assert_eq!(parse_time("2026-01-01").unwrap(), "2026-01-01");
        assert!(parse_time("4294967295d").is_err());
        assert!(parse_time("soom").is_err());
    }
}
