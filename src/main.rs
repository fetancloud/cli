mod api;
mod archive;
mod commands;
mod config;
mod context;
mod error;
mod output;
mod prompt;
mod registry;
mod signal;
mod sql;
mod sse;
#[cfg(test)]
mod test_server;
mod zone;

use std::io;
use std::process::ExitCode;

use anyhow::Result;
use clap::Parser;
use clap::error::ErrorKind;

use crate::commands::{Cli, Command, upgrade};
use crate::context::Context;
use crate::error::SilentExit;

fn main() -> ExitCode {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        output::restore_cursor();
        let _ = crossterm::terminal::disable_raw_mode();
        default_hook(info);
    }));

    let cli = Cli::try_parse().unwrap_or_else(|err| {
        if err.kind() == ErrorKind::DisplayVersion {
            // The install scripts expect the version on its own.
            println!("{}", env!("CARGO_PKG_VERSION"));
            std::process::exit(0);
        }
        err.exit()
    });

    let json = cli.globals.json;
    let Err(err) = run(cli) else {
        return ExitCode::SUCCESS;
    };
    if let Some(SilentExit(code)) = err.downcast_ref() {
        return ExitCode::from(*code as u8);
    }
    // The reader of our output, such as `head`, has seen enough.
    if let Some(err) = err.downcast_ref::<io::Error>()
        && err.kind() == io::ErrorKind::BrokenPipe
    {
        return ExitCode::SUCCESS;
    }
    if json {
        eprintln!("{}", error::to_json(&err));
    } else {
        output::print_error(&err);
    }
    ExitCode::FAILURE
}

fn run(cli: Cli) -> Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let result = runtime.block_on(async {
        let ctx = Context::new(cli.globals)?;
        let upgrading = matches!(cli.command, Command::Upgrade(_));
        cli.command.run(&ctx).await?;
        if !upgrading {
            upgrade::notify(&ctx).await;
        }
        Ok(())
    });
    // Blocking reads of stdin never finish, so don't wait for them.
    runtime.shutdown_background();
    result
}
