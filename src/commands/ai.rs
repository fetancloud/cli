use anyhow::Result;
use clap::{Args, Subcommand, value_parser};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::api::{ApiClient, Page};
use crate::context::Context;
use crate::output::{or_dash, print_fields, print_json};

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Browse AI models
    #[command(subcommand)]
    Models(ModelsCommand),
    /// Manage AI Gateway keys
    #[command(subcommand)]
    Keys(KeysCommand),
    /// List recent AI Gateway request logs
    Logs(LogsArgs),
    /// Show an AI Gateway request log entry
    Log {
        /// Log entry id
        id: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum ModelsCommand {
    /// List available models
    Ls(ModelsArgs),
    /// Show model details and pricing
    Get {
        /// Model id
        id: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum KeysCommand {
    /// List AI keys
    Ls,
    /// Create an AI Gateway key
    Create(CreateKeyArgs),
    /// Revoke an AI Gateway key
    Revoke {
        /// Key id
        id: String,
    },
}

#[derive(Debug, Args, Serialize)]
pub struct ModelsArgs {
    /// Search model names
    #[arg(long)]
    search: Option<String>,
    /// Filter by author
    #[arg(long)]
    author: Option<String>,
    /// Filter by capability
    #[arg(long, value_parser = ["tools", "reasoning", "structured_outputs", "vision"])]
    capability: Option<String>,
}

#[derive(Debug, Args, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateKeyArgs {
    /// Key name
    #[arg(long)]
    name: String,
    /// Monthly spend cap in santim
    #[arg(long = "budget-santim", value_name = "SANTIM")]
    #[serde(skip_serializing_if = "Option::is_none")]
    monthly_budget_santim: Option<u32>,
    /// ISO date or time when the key stops working
    #[arg(long = "expires", value_name = "DATE")]
    #[serde(skip_serializing_if = "Option::is_none")]
    expires_at: Option<String>,
}

#[derive(Debug, Args, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogsArgs {
    /// Filter by key id
    #[arg(long)]
    key_id: Option<String>,
    /// Filter by model id
    #[arg(long)]
    model: Option<String>,
    /// Filter by outcome
    #[arg(long, value_parser = ["success", "error"])]
    status: Option<String>,
    /// Number of entries
    #[arg(short = 'n', long, default_value = "20", value_parser = value_parser!(u8).range(1..=100))]
    limit: u8,
}

impl Command {
    pub async fn run(self, ctx: &Context) -> Result<()> {
        let api = ctx.team().await?;
        match self {
            Self::Models(ModelsCommand::Ls(args)) => list_models(ctx, &api, args).await,
            Self::Models(ModelsCommand::Get { id }) => get_model(ctx, &api, &id).await,
            Self::Keys(KeysCommand::Ls) => list_keys(ctx, &api).await,
            Self::Keys(KeysCommand::Create(args)) => create_key(ctx, &api, args).await,
            Self::Keys(KeysCommand::Revoke { id }) => revoke_key(ctx, &api, &id).await,
            Self::Logs(args) => list_logs(ctx, &api, args).await,
            Self::Log { id } => get_log(ctx, &api, &id).await,
        }
    }
}

async fn list_models(ctx: &Context, api: &ApiClient, args: ModelsArgs) -> Result<()> {
    #[derive(Deserialize)]
    struct Model {
        id: String,
        name: String,
        author: String,
        context_length: Option<u64>,
        input_price_santim: Option<f64>,
        output_price_santim: Option<f64>,
    }

    ctx.list(
        api.get_all(&["ai", "models"], args).await?,
        "No AI models matched.",
        ["ID", "NAME", "AUTHOR", "CONTEXT", "INPUT/1M", "OUTPUT/1M"],
        |model: Model| {
            [
                model.id,
                model.name,
                model.author,
                or_dash(model.context_length),
                or_dash(model.input_price_santim.map(format_santim)),
                or_dash(model.output_price_santim.map(format_santim)),
            ]
        },
    )
}

async fn get_model(ctx: &Context, api: &ApiClient, id: &str) -> Result<()> {
    #[derive(Deserialize)]
    struct Model {
        id: String,
        provider: String,
        author: String,
        name: String,
        description: Option<String>,
        context_length: Option<u64>,
        max_output_tokens: Option<u64>,
        input_modalities: Vec<String>,
        input_price_santim: Option<f64>,
        output_price_santim: Option<f64>,
        supports_tools: bool,
        supports_reasoning: bool,
        supports_structured_outputs: bool,
        released_at: String,
    }

    let response = api.get(&["ai", "model"], [("id", id)]).await?;
    ctx.show(response, |model: Model| {
        let has_vision = model.input_modalities.iter().any(|kind| kind == "image");
        let capabilities: Vec<_> = [
            ("tools", model.supports_tools),
            ("reasoning", model.supports_reasoning),
            ("structured_outputs", model.supports_structured_outputs),
            ("vision", has_vision),
        ]
        .into_iter()
        .filter_map(|(name, supported)| supported.then_some(name))
        .collect();
        let capabilities = (!capabilities.is_empty()).then(|| capabilities.join(", "));
        print_fields([
            ("id", model.id),
            ("name", model.name),
            ("author", model.author),
            ("provider", model.provider),
            ("context_length", or_dash(model.context_length)),
            ("max_output_tokens", or_dash(model.max_output_tokens)),
            (
                "input_price",
                or_dash(model.input_price_santim.map(format_santim)),
            ),
            (
                "output_price",
                or_dash(model.output_price_santim.map(format_santim)),
            ),
            ("capabilities", or_dash(capabilities)),
            ("released_at", model.released_at),
            ("description", or_dash(model.description)),
        ])
    })
}

async fn list_keys(ctx: &Context, api: &ApiClient) -> Result<()> {
    #[derive(Deserialize)]
    struct Key {
        id: String,
        name: String,
        prefix: String,
        last4: String,
        monthly_budget_santim: Option<f64>,
        month_to_date_spend_santim: f64,
        expires_at: Option<String>,
        revoked_at: Option<String>,
        last_used_at: Option<String>,
    }

    ctx.list(
        api.get(&["ai", "keys"], ()).await?,
        "No AI keys yet. Create one with `fetan ai keys create`.",
        [
            "ID",
            "NAME",
            "KEY",
            "BUDGET",
            "SPEND",
            "STATUS",
            "EXPIRES",
            "LAST USED",
        ],
        |key: Key| {
            let status = if key.revoked_at.is_some() {
                "revoked"
            } else {
                "active"
            };
            [
                key.id,
                key.name,
                format!("{}...{}", key.prefix, key.last4),
                or_dash(key.monthly_budget_santim.map(format_santim)),
                format_santim(key.month_to_date_spend_santim),
                status.to_owned(),
                or_dash(key.expires_at),
                or_dash(key.last_used_at),
            ]
        },
    )
}

async fn create_key(ctx: &Context, api: &ApiClient, args: CreateKeyArgs) -> Result<()> {
    #[derive(Deserialize)]
    struct CreatedKey {
        id: String,
        name: String,
        secret: String,
    }

    let response = api.post(&["ai", "keys"], args).await?;
    ctx.show(response, |key: CreatedKey| {
        println!("Created AI key {} ({}).", key.name, key.id);
        println!("Secret: {}", key.secret);
        ctx.note("Save this secret now. It won't be shown again.");
        Ok(())
    })
}

async fn revoke_key(ctx: &Context, api: &ApiClient, id: &str) -> Result<()> {
    ctx.confirm(format!("Revoke AI key {id}?"))?;
    let _: Value = api.delete(&["ai", "keys", id]).await?;
    ctx.report(
        json!({ "revoked": true, "id": id }),
        format!("Revoked AI key {id}."),
    )
}

async fn list_logs(ctx: &Context, api: &ApiClient, args: LogsArgs) -> Result<()> {
    #[derive(Deserialize)]
    struct Log {
        id: String,
        model: String,
        status: String,
        http_status: u16,
        input_tokens: u64,
        output_tokens: u64,
        cost_santim: f64,
        latency_ms: u64,
        created_at: String,
    }

    let page: Page<Value> = api.get(&["ai", "logs"], args).await?;
    ctx.list(
        page.items,
        "No AI request logs yet.",
        [
            "ID", "MODEL", "STATUS", "HTTP", "TOKENS", "COST", "LATENCY", "CREATED",
        ],
        |log: Log| {
            [
                log.id,
                log.model,
                log.status,
                log.http_status.to_string(),
                format!("{}/{}", log.input_tokens, log.output_tokens),
                format_santim(log.cost_santim),
                format!("{}ms", log.latency_ms),
                log.created_at,
            ]
        },
    )
}

async fn get_log(ctx: &Context, api: &ApiClient, id: &str) -> Result<()> {
    #[derive(Deserialize)]
    struct Log {
        id: String,
        model: String,
        source: String,
        status: String,
        http_status: u16,
        key_id: Option<String>,
        input_tokens: u64,
        output_tokens: u64,
        cached_tokens: u64,
        reasoning_tokens: u64,
        cost_santim: f64,
        latency_ms: u64,
        ttft_ms: Option<u64>,
        error: Option<String>,
        created_at: String,
        request_body: Option<Value>,
        response_body: Option<Value>,
    }

    let response = api.get(&["ai", "logs", id], ()).await?;
    ctx.show(response, |log: Log| {
        print_fields([
            ("id", log.id),
            ("model", log.model),
            ("source", log.source),
            ("status", log.status),
            ("http_status", log.http_status.to_string()),
            ("key_id", or_dash(log.key_id)),
            ("input_tokens", log.input_tokens.to_string()),
            ("output_tokens", log.output_tokens.to_string()),
            ("cached_tokens", log.cached_tokens.to_string()),
            ("reasoning_tokens", log.reasoning_tokens.to_string()),
            ("cost", format_santim(log.cost_santim)),
            ("latency", format!("{}ms", log.latency_ms)),
            (
                "first_token",
                or_dash(log.ttft_ms.map(|ms| format!("{ms}ms"))),
            ),
            ("error", or_dash(log.error)),
            ("created_at", log.created_at),
        ])?;
        for (title, body) in [
            ("Request body:", log.request_body),
            ("Response body:", log.response_body),
        ] {
            if let Some(body) = body {
                println!("\n{title}");
                print_json(&body)?;
            }
        }
        Ok(())
    })
}

fn format_santim(amount: f64) -> String {
    let decimals = if amount.fract() == 0.0 { 0 } else { 2 };
    format!("{amount:.decimals$} santim")
}
