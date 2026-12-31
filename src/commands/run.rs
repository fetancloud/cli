use std::process::Command;

use anyhow::{Context as _, Result};
use clap::Args;

use crate::commands::env;
use crate::context::Context;

#[derive(Debug, Args)]
pub struct RunArgs {
    /// Command and arguments to run
    #[arg(required = true, trailing_var_arg = true, allow_hyphen_values = true)]
    command: Vec<String>,
}

pub async fn run(ctx: &Context, args: RunArgs) -> Result<()> {
    let variables = env::resolve(&ctx.app(None).await?).await?;
    execute(shell_command(&args.command).envs(variables))
        .with_context(|| format!("Couldn't run {}", args.command[0]))
}

#[cfg(unix)]
fn shell_command(command: &[String]) -> Command {
    let mut process = Command::new(&command[0]);
    process.args(&command[1..]);
    process
}

/// Replaces this process, so that signals and the exit code need no forwarding.
#[cfg(unix)]
fn execute(command: &mut Command) -> Result<()> {
    Err(std::os::unix::process::CommandExt::exec(command).into())
}

/// Goes through `cmd.exe`, because tools such as npm are batch files on Windows.
#[cfg(windows)]
fn shell_command(command: &[String]) -> Command {
    use std::os::windows::process::CommandExt;

    let line: Vec<_> = command
        .iter()
        .map(|arg| {
            if arg.is_empty() || arg.contains([' ', '\t', '"', '&', '|', '<', '>', '^', '(', ')']) {
                format!("\"{}\"", arg.replace('"', "\"\""))
            } else {
                arg.clone()
            }
        })
        .collect();
    let mut process = Command::new("cmd.exe");
    process.raw_arg(format!("/d /s /c \"{}\"", line.join(" ")));
    process
}

#[cfg(windows)]
fn execute(command: &mut Command) -> Result<()> {
    // The child gets Ctrl-C from the console too. Listening keeps this process alive until it exits.
    let _ctrl_c = tokio::signal::windows::ctrl_c()?;
    let status = command.status()?;
    if status.success() {
        return Ok(());
    }
    Err(crate::error::SilentExit(status.code().unwrap_or(1)).into())
}
