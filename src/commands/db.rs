use std::io::{self, IsTerminal};

use anyhow::{Result, ensure};
use clap::{Args, Subcommand, value_parser};
use rustyline::DefaultEditor;
use rustyline::error::ReadlineError;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::api::{ApiClient, Named, find, pick_region};
use crate::commands::tunnel::{TunnelArgs, tunnel};
use crate::context::Context;
use crate::error::CliError;
use crate::output::{format_bytes, or_dash, print_error, print_fields};
use crate::prompt;
use crate::sql::QueryResult;

const ENGINES: [&str; 2] = ["postgres", "mysql"];

#[derive(Debug, Subcommand)]
pub enum Command {
    /// List databases in the team
    Ls(ListArgs),
    /// Show database details
    Get {
        /// Database id or name
        database: String,
    },
    /// Create a shared Postgres or MySQL database
    Create {
        /// Database name
        #[arg(long)]
        name: Option<String>,
        /// Database engine
        #[arg(long, value_parser = ENGINES)]
        engine: Option<String>,
        /// Region id or code
        #[arg(long)]
        region: Option<String>,
    },
    /// Rename a database or change its deletion protection
    Update {
        /// Database id or name
        database: String,
        #[command(flatten)]
        changes: Changes,
    },
    /// Delete a database
    Rm {
        /// Database id or name
        database: String,
    },
    /// Show or rotate database connection credentials
    Credentials {
        /// Database id or name
        database: String,
        /// Replace the password first
        #[arg(long)]
        rotate: bool,
    },
    /// Run SQL queries or an interactive SQL shell
    Connect(ConnectArgs),
    /// Forward a local port to a database
    Tunnel(TunnelArgs),
    /// Manage database backups
    #[command(subcommand)]
    Backups(BackupsCommand),
}

#[derive(Debug, Subcommand)]
pub enum BackupsCommand {
    /// List backups for a database
    Ls {
        /// Database id or name
        database: String,
    },
    /// Create a database backup
    Create {
        /// Database id or name
        database: String,
    },
    /// Delete a database backup
    Rm {
        /// Backup id
        backup_id: String,
    },
    /// Replace a database's data with a backup
    Restore {
        /// Backup id
        backup_id: String,
    },
}

#[derive(Debug, Args, Serialize)]
pub struct ListArgs {
    /// Filter by name
    #[arg(long)]
    search: Option<String>,
    /// Filter by engine
    #[arg(long, value_parser = ENGINES)]
    engine: Option<String>,
    /// Filter by status
    #[arg(long)]
    status: Option<String>,
}

#[derive(Debug, Args)]
#[group(required = true, multiple = true)]
pub struct Changes {
    /// New name
    #[arg(long)]
    name: Option<String>,
    /// Refuse to delete the database
    #[arg(long, conflicts_with = "no_deletion_protection")]
    deletion_protection: bool,
    /// Allow deleting the database
    #[arg(long)]
    no_deletion_protection: bool,
}

#[derive(Debug, Args)]
pub struct ConnectArgs {
    /// Database id or name
    database: String,
    /// Execute a SQL query and exit
    #[arg(long)]
    sql: Option<String>,
    /// Allow write operations
    #[arg(long)]
    write: bool,
    /// Maximum rows to return
    #[arg(short = 'n', long, default_value = "100", value_parser = value_parser!(u16).range(1..=1000))]
    limit: u16,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Database {
    pub id: String,
    pub name: String,
    status: String,
    host: Option<String>,
    port: Option<u16>,
    failure_reason: Option<String>,
    region: Region,
    pub managed_database: ManagedDatabase,
}

#[derive(Deserialize)]
struct Region {
    code: String,
    name: String,
}

#[derive(Deserialize)]
pub struct ManagedDatabase {
    pub engine: String,
    username: Option<String>,
    database_name: Option<String>,
    deletion_protection: bool,
}

#[derive(Serialize, Deserialize)]
pub struct Credentials {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    pub database: String,
    pub url: String,
}

impl Command {
    pub async fn run(self, ctx: &Context) -> Result<()> {
        let api = ctx.team().await?;
        match self {
            Self::Ls(args) => list(ctx, &api, args).await,
            Self::Get { database } => get(ctx, &api, &database).await,
            Self::Create {
                name,
                engine,
                region,
            } => create(ctx, &api, name, engine, region).await,
            Self::Update { database, changes } => update(ctx, &api, &database, changes).await,
            Self::Rm { database } => remove(ctx, &api, &database).await,
            Self::Credentials { database, rotate } => {
                credentials(ctx, &api, &database, rotate).await
            }
            Self::Connect(args) => connect(ctx, &api, args).await,
            Self::Tunnel(args) => tunnel(ctx, &api, args).await,
            Self::Backups(command) => match command {
                BackupsCommand::Ls { database } => list_backups(ctx, &api, &database).await,
                BackupsCommand::Create { database } => create_backup(ctx, &api, &database).await,
                BackupsCommand::Rm { backup_id } => remove_backup(ctx, &api, &backup_id).await,
                BackupsCommand::Restore { backup_id } => {
                    restore_backup(ctx, &api, &backup_id).await
                }
            },
        }
    }
}

pub async fn find_database(api: &ApiClient, id_or_name: &str) -> Result<Database> {
    let databases = api.get_all(&["databases"], ()).await?;
    find("Database", &databases, id_or_name)
}

async fn list(ctx: &Context, api: &ApiClient, args: ListArgs) -> Result<()> {
    ctx.list(
        api.get_all(&["databases"], args).await?,
        "No databases yet. Create one with `fetan db create`.",
        ["ID", "NAME", "ENGINE", "REGION", "STATUS"],
        |database: Database| {
            [
                database.id,
                database.name,
                database.managed_database.engine,
                database.region.code,
                database.status,
            ]
        },
    )
}

async fn get(ctx: &Context, api: &ApiClient, database: &str) -> Result<()> {
    let id = find_database(api, database).await?.id;
    let response = api.get(&["databases", &id], ()).await?;
    ctx.show(response, |database: Database| {
        let Database {
            region,
            managed_database: managed,
            ..
        } = database;
        let protection = if managed.deletion_protection {
            "enabled"
        } else {
            "disabled"
        };
        let fields = [
            ("id", database.id),
            ("name", database.name),
            ("status", database.status),
            ("engine", managed.engine),
            ("region", format!("{} ({})", region.name, region.code)),
            ("host", or_dash(database.host)),
            ("port", or_dash(database.port)),
            ("database", or_dash(managed.database_name)),
            ("username", or_dash(managed.username)),
            ("deletion protection", protection.to_owned()),
        ];
        let failure = database.failure_reason.map(|reason| ("failure", reason));
        print_fields(fields.into_iter().chain(failure))
    })
}

async fn create(
    ctx: &Context,
    api: &ApiClient,
    name: Option<String>,
    engine: Option<String>,
    region: Option<String>,
) -> Result<()> {
    let name = match name {
        Some(name) => name,
        None => prompt::text("Database name", None)?,
    };
    let engine = match &engine {
        Some(engine) => engine,
        None => *prompt::pick(
            "Choose an engine",
            &ENGINES,
            |engine| (*engine).to_owned(),
            "No engines available.",
            "Pass --engine <engine>.",
        )?,
    };
    let region = pick_region(api, region.as_deref()).await?;
    let body = json!({ "name": name, "engine": engine, "regionId": region.id });
    ctx.show(api.post(&["databases"], body).await?, |database: Named| {
        println!("Created {} ({}).", database.name, database.id);
        Ok(())
    })
}

async fn update(ctx: &Context, api: &ApiClient, database: &str, changes: Changes) -> Result<()> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Body {
        #[serde(skip_serializing_if = "Option::is_none")]
        name: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        deletion_protection: Option<bool>,
    }

    let id = find_database(api, database).await?.id;
    let set_protection = changes.deletion_protection || changes.no_deletion_protection;
    let body = Body {
        name: changes.name,
        deletion_protection: set_protection.then_some(changes.deletion_protection),
    };
    let response = api.patch(&["databases", &id], body).await?;
    ctx.show(response, |database: Named| {
        println!("Updated {} ({}).", database.name, database.id);
        Ok(())
    })
}

async fn remove(ctx: &Context, api: &ApiClient, database: &str) -> Result<()> {
    let Database { id, name, .. } = find_database(api, database).await?;
    ctx.confirm(format!("Delete database {name} ({id})?"))?;
    let _: Value = api.delete(&["databases", &id]).await?;
    ctx.report(
        json!({ "deleted": true, "id": id, "name": name }),
        format!("Deleted {name}."),
    )
}

async fn credentials(ctx: &Context, api: &ApiClient, database: &str, rotate: bool) -> Result<()> {
    let Database { id, name, .. } = find_database(api, database).await?;
    if rotate {
        ctx.confirm(format!("Rotate credentials for {name} ({id})?"))?;
        let _: Value = api
            .post(&["databases", &id, "credentials", "rotate"], ())
            .await?;
    }
    let response = api.get(&["databases", &id, "credentials"], ()).await?;
    ctx.show(response, |credentials: Credentials| {
        print_fields([
            ("host", credentials.host),
            ("port", credentials.port.to_string()),
            ("username", credentials.username),
            ("password", credentials.password),
            ("database", credentials.database),
            ("url", credentials.url),
        ])
    })
}

async fn connect(ctx: &Context, api: &ApiClient, args: ConnectArgs) -> Result<()> {
    #[derive(Deserialize)]
    struct Response {
        result: QueryResult,
    }

    let database = find_database(api, &args.database).await?;
    let query = async |sql: &str| {
        let body = json!({ "sql": sql, "readOnly": !args.write, "limit": args.limit });
        let response = api
            .post(&["databases", &database.id, "query"], body)
            .await?;
        ctx.show(response, |Response { result }| {
            ctx.note(result.print()?);
            Ok(())
        })
    };
    if let Some(sql) = &args.sql {
        return query(sql).await;
    }

    ensure!(
        io::stdin().is_terminal(),
        CliError::InputRequired("Pass --sql in non-interactive mode.".to_owned())
    );
    let (mode, suffix) = if args.write {
        ("read-write", " (rw)")
    } else {
        ("read-only", "")
    };
    ctx.note(format!(
        "Connected to {} ({}, {mode}). Type .exit or Ctrl+D to quit.",
        database.name, database.managed_database.engine
    ));
    let prompt = format!("{}{suffix}> ", database.name);
    let mut editor = DefaultEditor::new()?;
    loop {
        let line = match editor.readline(&prompt) {
            Err(ReadlineError::Interrupted | ReadlineError::Eof) => return Ok(()),
            line => line?,
        };
        match line.trim() {
            "" => {}
            ".exit" | "\\q" | "exit" => return Ok(()),
            sql => {
                editor.add_history_entry(sql)?;
                if let Err(err) = query(sql).await {
                    print_error(&err);
                }
            }
        }
    }
}

async fn list_backups(ctx: &Context, api: &ApiClient, database: &str) -> Result<()> {
    #[derive(Deserialize)]
    struct Backup {
        id: String,
        status: String,
        size_bytes: Option<u64>,
        created_at: String,
    }

    let database = find_database(api, database).await?;
    ctx.list(
        api.get_all(&["databases", &database.id, "backups"], ())
            .await?,
        format!("No backups yet for {}.", database.name),
        ["ID", "STATUS", "SIZE", "CREATED"],
        |backup: Backup| {
            [
                backup.id,
                backup.status,
                or_dash(backup.size_bytes.map(format_bytes)),
                backup.created_at,
            ]
        },
    )
}

async fn create_backup(ctx: &Context, api: &ApiClient, database: &str) -> Result<()> {
    #[derive(Deserialize)]
    struct Backup {
        id: String,
    }

    let database = find_database(api, database).await?;
    let response = api
        .post(&["databases", &database.id, "backups"], ())
        .await?;
    ctx.show(response, |backup: Backup| {
        println!("Created backup {} for {}.", backup.id, database.name);
        Ok(())
    })
}

async fn remove_backup(ctx: &Context, api: &ApiClient, id: &str) -> Result<()> {
    ctx.confirm(format!("Delete database backup {id}?"))?;
    let _: Value = api.delete(&["database-backups", id]).await?;
    ctx.report(
        json!({ "deleted": true, "id": id }),
        format!("Deleted backup {id}."),
    )
}

async fn restore_backup(ctx: &Context, api: &ApiClient, id: &str) -> Result<()> {
    ctx.confirm(format!(
        "Restore backup {id}? This replaces the database's current data with the backup."
    ))?;
    let response: Value = api.post(&["database-backups", id, "restore"], ()).await?;
    ctx.report(response, format!("Restoring backup {id}."))
}
