use std::collections::BTreeMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, bail, ensure};
use clap::{Args, Subcommand};
use futures_util::{StreamExt, TryStreamExt, stream};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::api::ApiClient;
use crate::config::write_private;
use crate::context::{AppScope, Context};
use crate::error::CliError;
use crate::output::{print_json, yes_no};

#[derive(Debug, Subcommand)]
pub enum Command {
    /// List variables
    Ls {
        /// List the variables shared by the team
        #[arg(long)]
        shared: bool,
        /// Filter by key
        #[arg(long)]
        search: Option<String>,
    },
    /// Set one or more variables (use KEY=- to read from stdin)
    Set {
        #[command(flatten)]
        options: SaveOptions,
        /// KEY=VALUE assignments
        #[arg(required = true, value_name = "KEY=VALUE")]
        assignments: Vec<String>,
    },
    /// Import variables from a .env file
    Import {
        #[command(flatten)]
        options: SaveOptions,
        /// Path to the .env file
        file: PathBuf,
    },
    /// Write application variables to a .env file
    Pull {
        /// Print to stdout instead of writing a file
        #[arg(long)]
        stdout: bool,
        /// Target file
        #[arg(default_value = ".env.local")]
        file: PathBuf,
    },
    /// Delete a variable
    Rm {
        /// Delete a variable shared by the team
        #[arg(long)]
        shared: bool,
        /// Variable key
        key: String,
    },
    /// Link a shared variable to the application
    Link {
        /// Variable key
        key: String,
    },
    /// Unlink a shared variable from the application
    Unlink {
        /// Variable key
        key: String,
    },
}

#[derive(Debug, Args)]
pub struct SaveOptions {
    /// Hide the values once set
    #[arg(long)]
    secret: bool,
    /// Share the variables with every application in the team
    #[arg(long)]
    shared: bool,
}

#[derive(Deserialize)]
struct AppVariable {
    id: String,
    key: String,
    value: Option<String>,
    sensitive: bool,
    source: String,
    overridden: bool,
}

#[derive(Deserialize)]
struct SharedVariable {
    key: String,
    value: Option<String>,
    sensitive: bool,
    link_by_default: bool,
    linked_count: u32,
}

impl Command {
    pub async fn run(self, ctx: &Context) -> Result<()> {
        match self {
            Self::Ls { shared, search } if shared => list_shared(ctx, search).await,
            Self::Ls { search, .. } => list(ctx, search).await,
            Self::Set {
                options,
                assignments,
            } => set(ctx, options, &assignments).await,
            Self::Import { options, file } => import(ctx, options, &file).await,
            Self::Pull { stdout, file } => pull(ctx, &file, stdout).await,
            Self::Rm { shared, key } => remove(ctx, &key, shared).await,
            Self::Link { key } => link(ctx, &key).await,
            Self::Unlink { key } => unlink(ctx, &key).await,
        }
    }
}

async fn list(ctx: &Context, search: Option<String>) -> Result<()> {
    let app = ctx.app(None).await?;
    let mut variables: Vec<Value> = app
        .api
        .get(&["applications", &app.id, "variables"], ())
        .await?;
    if let Some(search) = search {
        let search = search.to_uppercase();
        variables.retain(|variable| {
            let key = variable["key"].as_str().unwrap_or_default();
            key.to_uppercase().contains(&search)
        });
    }
    ctx.list(
        variables,
        "No variables yet. Add one with `fetan env set KEY=VALUE`.",
        ["KEY", "VALUE", "SOURCE"],
        |variable: AppVariable| {
            [
                variable.key,
                display_value(variable.value, variable.sensitive),
                if variable.overridden {
                    "team (overridden)".to_owned()
                } else {
                    variable.source
                },
            ]
        },
    )
}

async fn list_shared(ctx: &Context, search: Option<String>) -> Result<()> {
    let api = ctx.team().await?;
    ctx.list(
        api.get_all(&["variables"], [("search", search)]).await?,
        "No shared variables yet. Add one with `fetan env set --shared KEY=VALUE`.",
        ["KEY", "VALUE", "DEFAULT", "LINKED"],
        |variable: SharedVariable| {
            [
                variable.key,
                display_value(variable.value, variable.sensitive),
                yes_no(variable.link_by_default),
                variable.linked_count.to_string(),
            ]
        },
    )
}

fn display_value(value: Option<String>, sensitive: bool) -> String {
    if sensitive {
        return "<hidden>".to_owned();
    }
    value.unwrap_or_default()
}

/// Returns the id of a shared variable.
async fn find_shared(api: &ApiClient, key: &str) -> Result<String> {
    let variables: Vec<Value> = api.get_all(&["variables"], [("search", key)]).await?;
    variables
        .iter()
        .find(|variable| variable["key"] == key)
        .and_then(|variable| variable["id"].as_str().map(str::to_owned))
        .ok_or_else(|| CliError::NotFound(format!("Shared variable {key}")).into())
}

async fn set(ctx: &Context, options: SaveOptions, assignments: &[String]) -> Result<()> {
    let mut variables = Vec::new();
    for assignment in assignments {
        let (key, value) = assignment
            .split_once('=')
            .filter(|(key, _)| !key.is_empty())
            .context("Pass variables as KEY=VALUE.")?;
        let mut value = value.to_owned();
        if value == "-" && assignments.len() == 1 {
            value = io::read_to_string(io::stdin())?;
            let line_length = value.trim_end_matches(['\r', '\n']).len();
            value.truncate(line_length);
            ensure!(!value.is_empty(), "There was no value for {key} on stdin.");
        }
        variables.push((key.to_owned(), value));
    }
    let keys: Vec<_> = variables.iter().map(|(key, _)| key.clone()).collect();
    let saved = save(ctx, options, variables).await?;
    ctx.report(saved, format!("Set {}.", keys.join(", ")))
}

async fn import(ctx: &Context, options: SaveOptions, file: &Path) -> Result<()> {
    let content = std::fs::read_to_string(file)
        .with_context(|| format!("Couldn't read {}", file.display()))?;
    let variables = parse_dotenv(&content);
    let count = variables.len();
    let saved = save(ctx, options, variables).await?;
    ctx.report(
        saved,
        format!("Imported {count} variable(s) from {}.", file.display()),
    )
}

async fn save(
    ctx: &Context,
    options: SaveOptions,
    variables: Vec<(String, String)>,
) -> Result<Vec<Value>> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct NewVariable<'a> {
        key: String,
        value: String,
        sensitive: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        resource_id: Option<&'a str>,
    }

    let (api, app_id) = if options.shared {
        (ctx.team().await?, None)
    } else {
        let app = ctx.app(None).await?;
        (app.api, Some(app.id))
    };
    let mut saved = Vec::new();
    for (key, value) in variables {
        let variable = NewVariable {
            key,
            value,
            sensitive: options.secret,
            resource_id: app_id.as_deref(),
        };
        saved.push(api.post(&["variables"], variable).await?);
    }
    Ok(saved)
}

async fn pull(ctx: &Context, file: &Path, stdout: bool) -> Result<()> {
    let variables = resolve(&ctx.app(None).await?).await?;
    let count = variables.len();
    if stdout && ctx.globals.json {
        return print_json(&BTreeMap::from_iter(variables));
    }
    let content: String = variables
        .iter()
        .map(|(key, value)| format!("{key}={}\n", quote(value)))
        .collect();
    if stdout {
        io::stdout().write_all(content.as_bytes())?;
        return Ok(());
    }
    write_private(file, &content).with_context(|| format!("Couldn't write {}", file.display()))?;
    ctx.report(
        json!({ "file": file, "count": count }),
        format!("Wrote {count} variable(s) to {}.", file.display()),
    )
}

/// Reads the variables an application runs with, including secrets.
pub async fn resolve(app: &AppScope) -> Result<Vec<(String, String)>> {
    #[derive(Deserialize)]
    struct Revealed {
        value: String,
    }

    let variables: Vec<AppVariable> = app
        .api
        .get(&["applications", &app.id, "variables"], ())
        .await?;
    stream::iter(variables)
        .filter(|variable| std::future::ready(!variable.overridden))
        .map(async |variable| {
            if !variable.sensitive {
                return Ok((variable.key, variable.value.unwrap_or_default()));
            }
            let revealed: Revealed = app
                .api
                .post(&["variables", &variable.id, "reveal"], ())
                .await?;
            Ok((variable.key, revealed.value))
        })
        .buffered(8)
        .try_collect()
        .await
}

async fn remove(ctx: &Context, key: &str, shared: bool) -> Result<()> {
    let (api, id) = if shared {
        let api = ctx.team().await?;
        let id = find_shared(&api, key).await?;
        (api, id)
    } else {
        let app = ctx.app(None).await?;
        let mut variables: Vec<AppVariable> = app
            .api
            .get(&["applications", &app.id, "variables"], ())
            .await?;
        variables.retain(|variable| variable.key == key);
        let own = variables
            .iter()
            .position(|variable| variable.source == "application");
        match own {
            Some(index) => (app.api, variables.swap_remove(index).id),
            None if variables.is_empty() => {
                bail!(CliError::NotFound(format!("Variable {key}")))
            }
            None => {
                bail!(
                    "{key} is a shared variable. Use `fetan env unlink {key}` or pass `--shared`."
                )
            }
        }
    };
    ctx.confirm(if shared {
        format!("Delete {key} for every application in the team?")
    } else {
        format!("Delete {key}?")
    })?;
    let response: Value = api.delete(&["variables", &id]).await?;
    ctx.report(response, format!("Deleted {key}."))
}

async fn link(ctx: &Context, key: &str) -> Result<()> {
    let app = ctx.app(None).await?;
    let id = find_shared(&app.api, key).await?;
    let _: Value = app
        .api
        .post(&["applications", &app.id, "variables", &id], ())
        .await?;
    ctx.report(
        json!({ "linked": true, "id": id, "key": key }),
        format!("Linked {key}."),
    )
}

async fn unlink(ctx: &Context, key: &str) -> Result<()> {
    let app = ctx.app(None).await?;
    let id = find_shared(&app.api, key).await?;
    let _: Value = app
        .api
        .delete(&["applications", &app.id, "variables", &id])
        .await?;
    ctx.report(
        json!({ "unlinked": true, "id": id, "key": key }),
        format!("Unlinked {key}."),
    )
}

fn parse_dotenv(content: &str) -> Vec<(String, String)> {
    let mut variables = Vec::new();
    let mut rest = content;
    while !rest.is_empty() {
        let (line, next_lines) = split_line(rest);
        let (key, value) = line.split_once('=').unwrap_or_default();
        let key = key.trim();
        let key = key.strip_prefix("export ").unwrap_or(key).trim_start();
        if key.is_empty() || key.starts_with('#') {
            rest = next_lines;
            continue;
        }
        // A quoted value can span lines.
        let from_value = rest[line.len() - value.len()..].trim_start_matches([' ', '\t']);
        let (value, after) = parse_quoted(from_value).unwrap_or_else(|| {
            let value = value.split_once(" #").map_or(value, |(value, _)| value);
            (value.trim().to_owned(), &rest[line.len()..])
        });
        variables.push((key.to_owned(), value));
        rest = split_line(after).1;
    }
    variables
}

fn split_line(text: &str) -> (&str, &str) {
    text.split_once('\n').unwrap_or((text, ""))
}

/// Returns the value of a quoted string and the text after it.
fn parse_quoted(text: &str) -> Option<(String, &str)> {
    if let Some(text) = text.strip_prefix('\'') {
        let (value, after) = text.split_once('\'')?;
        return Some((value.to_owned(), after));
    }
    let mut chars = text.strip_prefix('"')?.chars();
    let mut value = String::new();
    loop {
        match chars.next()? {
            '"' => return Some((value, chars.as_str())),
            '\\' => match chars.next()? {
                'n' => value.push('\n'),
                'r' => value.push('\r'),
                c @ ('"' | '\\') => value.push(c),
                c => value.extend(['\\', c]),
            },
            c => value.push(c),
        }
    }
}

fn quote(value: &str) -> String {
    let is_plain = |c: char| !c.is_whitespace() && !matches!(c, '"' | '\'' | '\\' | '#' | '$');
    if !value.is_empty() && value.chars().all(is_plain) {
        return value.to_owned();
    }
    let escaped = value
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r");
    format!("\"{escaped}\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_dotenv_files() {
        let content = r#"
            # database config
            PORT=3000
            export NODE_ENV=production
            GREETING="hello\nworld" # said on start
            WINDOWS_PATH="C:\\new\temp"
            SINGLE='literal $VALUE # kept' # dropped
            INLINE=abc # trailing comment
            EMPTY=
            PEM="-----BEGIN KEY-----
AB==
-----END KEY-----"
            UNCLOSED="abc
            =ignored
            ignored
        "#;
        let expected = [
            ("PORT", "3000"),
            ("NODE_ENV", "production"),
            ("GREETING", "hello\nworld"),
            ("WINDOWS_PATH", "C:\\new\\temp"),
            ("SINGLE", "literal $VALUE # kept"),
            ("INLINE", "abc"),
            ("EMPTY", ""),
            ("PEM", "-----BEGIN KEY-----\nAB==\n-----END KEY-----"),
            ("UNCLOSED", "\"abc"),
        ];
        let expected = expected.map(|(key, value)| (key.to_owned(), value.to_owned()));
        assert_eq!(parse_dotenv(content), expected);
    }

    #[test]
    fn quoted_values_survive_a_round_trip() {
        for value in [
            "simple",
            "",
            "a b\nc",
            r"C:\new",
            r#"{"a": "\n"}"#,
            "'x'",
            "#1",
            "\r\n",
        ] {
            let parsed = parse_dotenv(&format!("KEY={}", quote(value)));
            assert_eq!(parsed, [("KEY".to_owned(), value.to_owned())]);
        }
    }
}
