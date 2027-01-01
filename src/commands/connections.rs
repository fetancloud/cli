use anyhow::{Context as _, Result, ensure};
use clap::Subcommand;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::api::{ApiClient, Named};
use crate::context::Context;

#[derive(Debug, Subcommand)]
pub enum Command {
    /// List resources connected to the application
    Ls,
    /// Inject a managed resource URL into the application
    Add {
        /// Database name or id, or an application with --application
        target: String,
        /// Connect another application instead of a database
        #[arg(long)]
        application: bool,
        /// Variable prefix, for example DATABASE for DATABASE_URL
        #[arg(long)]
        prefix: Option<String>,
    },
    /// Disconnect a resource by connection id or target name
    Rm { target: String },
}

#[derive(Deserialize)]
struct Connection {
    id: String,
    target: Target,
    variable: String,
}

#[derive(Deserialize)]
struct Target {
    kind: String,
    name: String,
}

pub async fn resolve(api: &ApiClient, target: &str, application: bool) -> Result<String> {
    let (path, prefix) = if application {
        ("applications", "app_")
    } else {
        ("databases", "db_")
    };
    if target.starts_with(prefix) {
        let item: Named = api.get(&[path, target], ()).await?;
        return Ok(item.id);
    }
    let matches: Vec<Named> = api.get_all(&[path], [("search", target)]).await?;
    matches
        .into_iter()
        .find(|item| item.name == target)
        .map(|item| item.id)
        .with_context(|| format!("No match for {target} in this team's {path}."))
}

impl Command {
    pub async fn run(self, ctx: &Context) -> Result<()> {
        let app = ctx.app(None).await?;
        let path = ["applications", &app.id, "connections"];
        match self {
            Self::Ls => ctx.list(
                app.api.get(&path, ()).await?,
                "No connections yet.",
                ["ID", "KIND", "TARGET", "VARIABLE"],
                |item: Connection| [item.id, item.target.kind, item.target.name, item.variable],
            ),
            Self::Add {
                target,
                application,
                prefix,
            } => {
                let target_id = resolve(&app.api, &target, application).await?;
                let prefix =
                    prefix
                        .as_deref()
                        .unwrap_or(if application { "APP" } else { "DATABASE" });
                let created: Value = app
                    .api
                    .post(&path, json!({"targetId": target_id, "prefix": prefix}))
                    .await?;
                ctx.report(
                    created,
                    format!("Connected {target} as {prefix}_URL. Redeploy to use it."),
                )
            }
            Self::Rm { target } => {
                let items: Vec<Connection> = app.api.get(&path, ()).await?;
                let mut matches = items.iter().filter(|item| item.target.name == target);
                let item = match items.iter().find(|item| item.id == target) {
                    Some(item) => item,
                    None => {
                        let item = matches
                            .next()
                            .with_context(|| format!("No connection to {target}."))?;
                        ensure!(
                            matches.next().is_none(),
                            "Multiple connections match {target}. Use a connection id."
                        );
                        item
                    }
                };
                ctx.confirm(format!(
                    "Disconnect {} ({})?",
                    item.target.name, item.variable
                ))?;
                let removed: Value = app
                    .api
                    .delete(&["applications", &app.id, "connections", &item.id])
                    .await?;
                ctx.report(
                    removed,
                    format!("Disconnected {}. Redeploy to apply.", item.target.name),
                )
            }
        }
    }
}
