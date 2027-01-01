use std::io::{self, IsTerminal};

use anyhow::{Context, Result, bail, ensure};
use dialoguer::{FuzzySelect, Input, Password};

use crate::error::CliError;

/// Asks the user to choose an item, unless there is only one.
pub fn pick<'a, T>(
    message: &str,
    items: &'a [T],
    label: impl Fn(&T) -> String,
    empty: &'static str,
    not_interactive: &'static str,
) -> Result<&'a T> {
    match items {
        [] => bail!(empty),
        [item] => return Ok(item),
        _ => ensure!(
            io::stdin().is_terminal(),
            CliError::InputRequired(not_interactive.to_owned())
        ),
    }
    let index = FuzzySelect::new()
        .with_prompt(message)
        .items(items.iter().map(label))
        .default(0)
        .interact_opt()?
        .context("Cancelled.")?;
    Ok(&items[index])
}

pub fn text(message: &str, default: Option<String>) -> Result<String> {
    if !io::stdin().is_terminal() {
        return default.ok_or_else(|| {
            let hint = format!("Pass a flag for \"{message}\" in non-interactive mode.");
            CliError::InputRequired(hint).into()
        });
    }
    let mut input = Input::<String>::new().with_prompt(message);
    if let Some(default) = default {
        input = input.default(default);
    }
    Ok(input.interact_text()?.trim().to_owned())
}

pub fn password(message: &str) -> Result<String> {
    let value = Password::new().with_prompt(message).interact()?;
    Ok(value.trim().to_owned())
}
