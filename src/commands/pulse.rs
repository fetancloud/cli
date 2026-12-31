use std::fmt;
use std::io::{self, Write};

use anyhow::Result;
use clap::{Args, Subcommand, value_parser};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::api::{ApiClient, Named, find};
use crate::context::Context;
use crate::output::{escape_control, print_fields, yes_no};

#[derive(Debug, Subcommand)]
pub enum Command {
    /// List Pulse apps
    Ls(ListArgs),
    /// Show a Pulse app
    Get {
        /// Pulse app id or name
        id: String,
    },
    /// Create a Pulse app
    Create(CreateArgs),
    /// Delete a Pulse app
    Rm {
        /// Pulse app id or name
        id: String,
    },
    /// Reveal a Pulse app secret
    Secret {
        /// Pulse app id or name
        id: String,
    },
    /// Rotate a Pulse app secret
    RotateKey {
        /// Pulse app id or name
        id: String,
        /// Hours the old secret keeps working
        #[arg(long, value_parser = value_parser!(u16).range(1..=720))]
        grace_hours: Option<u16>,
    },
    /// Publish a Pulse event
    Send {
        /// Pulse app id or name
        id: String,
        #[command(flatten)]
        event: EventArgs,
    },
    /// Stream live Pulse events
    Debug {
        /// Pulse app id or name
        id: String,
    },
}

#[derive(Debug, Args, Serialize)]
pub struct ListArgs {
    /// Filter by name
    #[arg(long)]
    search: Option<String>,
    /// Filter by status
    #[arg(long, value_parser = ["active", "disabled"])]
    status: Option<String>,
}

#[derive(Debug, Args, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateArgs {
    /// Pulse app name
    name: String,
    /// Allow client-to-client events
    #[arg(long)]
    client_events: bool,
    /// Require user authentication
    #[arg(long = "user-auth")]
    user_auth_required: bool,
    /// Allowed origins (default: all)
    #[arg(long = "origin", num_args = 1.., value_name = "ORIGIN")]
    allowed_origins: Vec<String>,
}

#[derive(Debug, Args, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EventArgs {
    /// Channel name
    #[arg(long)]
    channel: String,
    /// Event name
    #[arg(long)]
    event: String,
    /// Event payload
    #[arg(long)]
    data: String,
    /// Socket id that shouldn't receive the event
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    socket_id: Option<String>,
}

#[derive(Deserialize)]
struct PulseApp {
    id: String,
    name: String,
    key: String,
    status: String,
    client_events: bool,
    user_auth_required: bool,
    allowed_origins: Vec<String>,
    created_at: String,
}

#[derive(Deserialize)]
struct Secret {
    secret: String,
}

/// A message, or a change to a channel, its members or a connection.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Event {
    #[serde(rename = "type")]
    kind: String,
    channel: Option<String>,
    event: Option<String>,
    data: Option<String>,
    user_id: Option<String>,
    socket_id: Option<String>,
}

impl fmt::Display for Event {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(channel) = &self.channel {
            write!(f, "[{channel}] ")?;
        }
        f.write_str(self.event.as_ref().unwrap_or(&self.kind))?;
        let detail = self.data.as_ref().or(self.user_id.as_ref());
        match detail.or(self.socket_id.as_ref()) {
            Some(detail) => write!(f, ": {detail}"),
            None => Ok(()),
        }
    }
}

impl Command {
    pub async fn run(self, ctx: &Context) -> Result<()> {
        let api = ctx.team().await?;
        match self {
            Self::Ls(args) => list(ctx, &api, args).await,
            Self::Get { id } => get(ctx, &api, &id).await,
            Self::Create(args) => create(ctx, &api, args).await,
            Self::Rm { id } => remove(ctx, &api, &id).await,
            Self::Secret { id } => reveal_secret(ctx, &api, &id).await,
            Self::RotateKey { id, grace_hours } => rotate_key(ctx, &api, &id, grace_hours).await,
            Self::Send { id, event } => send(ctx, &api, &id, event).await,
            Self::Debug { id } => debug(ctx, &api, &id).await,
        }
    }
}

async fn find_app(api: &ApiClient, id_or_name: &str) -> Result<Named> {
    let apps = api.get_all(&["pulse", "apps"], ()).await?;
    find("Pulse app", &apps, id_or_name)
}

async fn list(ctx: &Context, api: &ApiClient, args: ListArgs) -> Result<()> {
    ctx.list(
        api.get_all(&["pulse", "apps"], args).await?,
        "No Pulse apps yet. Create one with `fetan pulse create <name>`.",
        [
            "ID",
            "NAME",
            "KEY",
            "STATUS",
            "CLIENT EVENTS",
            "USER AUTH",
            "CREATED",
        ],
        |app: PulseApp| {
            [
                app.id,
                app.name,
                app.key,
                app.status,
                yes_no(app.client_events),
                yes_no(app.user_auth_required),
                app.created_at,
            ]
        },
    )
}

async fn get(ctx: &Context, api: &ApiClient, id: &str) -> Result<()> {
    let id = find_app(api, id).await?.id;
    let response = api.get(&["pulse", "apps", &id], ()).await?;
    ctx.show(response, |app: PulseApp| {
        let origins = if app.allowed_origins.is_empty() {
            "*".to_owned()
        } else {
            app.allowed_origins.join(", ")
        };
        print_fields([
            ("id", app.id),
            ("name", app.name),
            ("key", app.key),
            ("status", app.status),
            ("client_events", yes_no(app.client_events)),
            ("user_auth_required", yes_no(app.user_auth_required)),
            ("allowed_origins", origins),
            ("created_at", app.created_at),
        ])
    })
}

async fn create(ctx: &Context, api: &ApiClient, args: CreateArgs) -> Result<()> {
    #[derive(Deserialize)]
    struct CreatedApp {
        id: String,
        name: String,
        key: String,
        secret: String,
    }

    let response = api.post(&["pulse", "apps"], args).await?;
    ctx.show(response, |app: CreatedApp| {
        println!("Created Pulse app {} ({}).", app.name, app.id);
        println!("Key: {}", app.key);
        println!("Secret: {}", app.secret);
        ctx.note("Save this secret now or reveal it later with `fetan pulse secret`.");
        Ok(())
    })
}

async fn remove(ctx: &Context, api: &ApiClient, id: &str) -> Result<()> {
    let Named { id, name } = find_app(api, id).await?;
    ctx.confirm(format!("Delete Pulse app {name} ({id})?"))?;
    let _: Value = api.delete(&["pulse", "apps", &id]).await?;
    ctx.report(
        json!({ "deleted": true, "id": id, "name": name }),
        format!("Deleted {name}."),
    )
}

async fn reveal_secret(ctx: &Context, api: &ApiClient, id: &str) -> Result<()> {
    let id = find_app(api, id).await?.id;
    let response = api.get(&["pulse", "apps", &id, "secret"], ()).await?;
    ctx.show(response, |Secret { secret }| {
        println!("{secret}");
        Ok(())
    })
}

async fn rotate_key(
    ctx: &Context,
    api: &ApiClient,
    id: &str,
    grace_hours: Option<u16>,
) -> Result<()> {
    let Named { id, name } = find_app(api, id).await?;
    ctx.confirm(format!("Rotate secret for Pulse app {name} ({id})?"))?;
    let body = match grace_hours {
        Some(hours) => json!({ "graceHours": hours }),
        None => json!({}),
    };
    let Secret { secret } = api
        .post(&["pulse", "apps", &id, "keys", "rotate"], body)
        .await?;
    ctx.report(
        json!({ "id": id, "secret": secret }),
        format!("Rotated secret for {name}.\nSecret: {secret}"),
    )
}

async fn send(ctx: &Context, api: &ApiClient, id: &str, event: EventArgs) -> Result<()> {
    let id = find_app(api, id).await?.id;
    let _: Value = api.post(&["pulse", "apps", &id, "events"], &event).await?;
    let EventArgs { channel, event, .. } = event;
    ctx.report(
        json!({ "sent": true, "id": id, "channel": channel, "event": event }),
        format!("Sent {event} to {channel}."),
    )
}

async fn debug(ctx: &Context, api: &ApiClient, id: &str) -> Result<()> {
    let Named { id, name } = find_app(api, id).await?;
    let mut events = api.stream(&["pulse", "apps", &id, "debug"], ()).await?;
    ctx.note(format!("Streaming debug events for {name} ({id})..."));
    while let Some(event) = events.next::<Value>().await? {
        if ctx.globals.json {
            writeln!(io::stdout(), "{event}")?;
        } else {
            let event = Event::deserialize(event)?.to_string();
            writeln!(io::stdout(), "{}", escape_control(&event))?;
        }
    }
    Ok(())
}
