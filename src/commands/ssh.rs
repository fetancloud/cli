use std::io::{self, IsTerminal, Write};
use std::pin::pin;

use anyhow::Result;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use clap::Args;
use crossterm::terminal;
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::AsyncReadExt;
use tokio::task::JoinSet;

use crate::api::ApiClient;
use crate::context::{AppScope, Context};
use crate::error::SilentExit;
use crate::prompt;
use crate::signal::stop_requested;
use crate::sse::SseReader;

#[derive(Debug, Args)]
pub struct SshArgs {
    /// Application id or name
    #[arg(id = "application", value_name = "APP")]
    app: Option<String>,
    /// Workload id or name
    #[arg(long)]
    workload: Option<String>,
    /// Command to run instead of a shell
    #[arg(last = true)]
    command: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TerminalEvent {
    session_id: Option<String>,
    output: Option<String>,
    exit_code: Option<i32>,
}

/// A shell in a running workload.
#[derive(Clone)]
struct Session {
    api: ApiClient,
    app_id: String,
    workload_id: String,
    id: String,
}

impl Session {
    async fn forward_input(self) -> Result<()> {
        let mut stdin = tokio::io::stdin();
        let mut buffer = vec![0; 4096];
        for seq in 1.. {
            let length = stdin.read(&mut buffer).await?;
            if length == 0 {
                break;
            }
            let body = json!({
                "workloadId": self.workload_id,
                "sessionId": self.id,
                "seq": seq,
                "data": STANDARD.encode(&buffer[..length]),
            });
            self.send("input", body).await?;
        }
        Ok(())
    }

    #[cfg(unix)]
    async fn forward_resizes(self) -> Result<()> {
        use tokio::signal::unix::{SignalKind, signal};

        let mut resized = signal(SignalKind::window_change())?;
        while resized.recv().await.is_some() {
            let (columns, rows) = terminal_size();
            let body = json!({
                "workloadId": self.workload_id,
                "sessionId": self.id,
                "cols": columns,
                "rows": rows,
            });
            self.send("resize", body).await?;
        }
        Ok(())
    }

    async fn send(&self, action: &str, body: Value) -> Result<()> {
        let _: Value = self
            .api
            .post(&["applications", &self.app_id, "terminal", action], body)
            .await?;
        Ok(())
    }
}

pub async fn ssh(ctx: &Context, args: SshArgs) -> Result<()> {
    let scope = ctx.app_or_pick(args.app).await?;
    let app = scope.get().await?;
    let is_shell = args.command.is_empty();
    let workload = if is_shell && args.workload.is_none() {
        prompt::pick(
            "Choose a workload",
            &app.workloads,
            |workload| format!("{} ({})", workload.name, workload.id),
            "This application has no workloads.",
            "Multiple workloads found. Pass --workload <id>.",
        )?
    } else {
        app.workload(args.workload.as_deref())?
    };

    let (columns, rows) = terminal_size();
    let mut query = vec![
        ("workloadId", workload.id.clone()),
        ("cols", columns.to_string()),
        ("rows", rows.to_string()),
    ];
    query.extend(args.command.into_iter().map(|part| ("command", part)));
    let events = scope
        .api
        .stream(&["applications", &scope.id, "terminal"], query)
        .await?;
    let result = attach(&scope, &workload.id, is_shell, events).await;
    let _ = terminal::disable_raw_mode();
    result
}

async fn attach(
    scope: &AppScope,
    workload_id: &str,
    is_shell: bool,
    mut events: SseReader,
) -> Result<()> {
    let mut forwarders = JoinSet::new();
    let mut stop = pin!(stop_requested());
    let mut stdout = io::stdout();
    loop {
        let event = tokio::select! {
            () = &mut stop => return Err(SilentExit(130).into()),
            Some(stopped) = forwarders.join_next() => {
                stopped??;
                continue;
            }
            event = events.next::<TerminalEvent>() => event?,
        };
        let Some(event) = event else {
            return Ok(());
        };
        if let Some(id) = event.session_id
            && is_shell
            && forwarders.is_empty()
        {
            if io::stdin().is_terminal() {
                terminal::enable_raw_mode()?;
            }
            let session = Session {
                api: scope.api.clone(),
                app_id: scope.id.clone(),
                workload_id: workload_id.to_owned(),
                id,
            };
            #[cfg(unix)]
            forwarders.spawn(session.clone().forward_resizes());
            forwarders.spawn(session.forward_input());
        }
        if let Some(output) = event.output {
            stdout.write_all(&STANDARD.decode(output)?)?;
            stdout.flush()?;
        }
        match event.exit_code {
            None => {}
            Some(0) => return Ok(()),
            Some(code) => return Err(SilentExit(code).into()),
        }
    }
}

fn terminal_size() -> (u16, u16) {
    terminal::size()
        .ok()
        .filter(|(columns, rows)| *columns > 0 && *rows > 0)
        .unwrap_or((80, 24))
}
