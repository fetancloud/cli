use std::io::{self, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, ensure};
use clap::{Args, Subcommand, value_parser};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::api::{ApiClient, Named};
use crate::context::Context;
use crate::output::{or_dash, print_fields};
use crate::zone::parse_zone_file;

const ZONE_STATUSES: [&str; 6] = [
    "pending",
    "active",
    "moved",
    "expired",
    "transfer_pending",
    "transferred_out",
];

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Manage DNS zones
    #[command(subcommand)]
    Zones(ZonesCommand),
    /// Manage DNS records
    #[command(subcommand)]
    Records(RecordsCommand),
}

#[derive(Debug, Subcommand)]
pub enum ZonesCommand {
    /// List domains in the team
    Ls(ListZonesArgs),
    /// Show domain details
    Get {
        /// Domain name
        domain: String,
    },
    /// Add a domain zone
    Add {
        /// Domain name
        domain: String,
    },
    /// Remove a domain zone
    Rm {
        /// Domain name
        domain: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum RecordsCommand {
    /// List DNS records for a domain
    Ls {
        /// Domain name
        domain: String,
        #[command(flatten)]
        filters: RecordFilters,
        /// Show only one page of records
        #[arg(long, value_parser = value_parser!(u32).range(1..))]
        page: Option<u32>,
    },
    /// Add a DNS record
    Add {
        /// Domain name
        domain: String,
        #[command(flatten)]
        record: NewRecord,
    },
    /// Delete a DNS record
    Rm {
        /// Domain name
        domain: String,
        /// Record id
        id: String,
    },
    /// Import DNS records from a BIND zone file
    Import {
        /// Domain name
        domain: String,
        /// BIND zone file
        file: PathBuf,
    },
    /// Export DNS records as a BIND zone file
    Export {
        /// Domain name
        domain: String,
        /// Output file (default: stdout)
        file: Option<PathBuf>,
    },
}

#[derive(Debug, Args, Serialize)]
pub struct ListZonesArgs {
    /// Filter by domain name
    #[arg(long)]
    search: Option<String>,
    /// Filter by status
    #[arg(long, value_parser = ZONE_STATUSES)]
    status: Option<String>,
}

#[derive(Debug, Args, Serialize)]
pub struct RecordFilters {
    /// Filter by record type
    #[arg(long = "type", value_name = "TYPE")]
    #[serde(rename = "type")]
    kind: Option<String>,
    /// Search records
    #[arg(long)]
    search: Option<String>,
}

#[derive(Debug, Args, Serialize)]
pub struct NewRecord {
    /// Record type (A, AAAA, CNAME, TXT, MX, ...)
    #[arg(long = "type", value_name = "TYPE")]
    #[serde(rename = "type")]
    kind: String,
    /// Record name
    #[arg(long)]
    name: String,
    /// Record value
    #[arg(long)]
    content: String,
    /// TTL in seconds
    #[arg(long, value_parser = value_parser!(u32).range(60..=604_800))]
    #[serde(skip_serializing_if = "Option::is_none")]
    ttl: Option<u32>,
    /// Priority of a mail server
    #[arg(long)]
    #[serde(skip_serializing_if = "Option::is_none")]
    priority: Option<u16>,
}

#[derive(Deserialize)]
struct Zone {
    id: String,
    name: String,
    source: String,
    zone_status: String,
    nameservers: Vec<String>,
    dnssec: String,
    created_at: String,
    registration: Option<Registration>,
}

#[derive(Deserialize)]
struct Registration {
    status: String,
    expires_at: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecordPage {
    records: Vec<Value>,
    total_count: u32,
    total_pages: u32,
}

impl Command {
    pub async fn run(self, ctx: &Context) -> Result<()> {
        let api = ctx.team().await?;
        match self {
            Self::Zones(command) => match command {
                ZonesCommand::Ls(args) => list_zones(ctx, &api, args).await,
                ZonesCommand::Get { domain } => get_zone(ctx, &api, &domain).await,
                ZonesCommand::Add { domain } => add_zone(ctx, &api, &domain).await,
                ZonesCommand::Rm { domain } => remove_zone(ctx, &api, &domain).await,
            },
            Self::Records(command) => match command {
                RecordsCommand::Ls {
                    domain,
                    filters,
                    page,
                } => list_records(ctx, &api, &domain, &filters, page).await,
                RecordsCommand::Add { domain, record } => {
                    add_record(ctx, &api, &domain, record).await
                }
                RecordsCommand::Rm { domain, id } => remove_record(ctx, &api, &domain, &id).await,
                RecordsCommand::Import { domain, file } => {
                    import_records(ctx, &api, &domain, &file).await
                }
                RecordsCommand::Export { domain, file } => {
                    export_records(ctx, &api, &domain, file.as_deref()).await
                }
            },
        }
    }
}

async fn list_zones(ctx: &Context, api: &ApiClient, args: ListZonesArgs) -> Result<()> {
    ctx.list(
        api.get_all(&["domains"], args).await?,
        "No domains yet. Add one with `fetan dns zones add <domain>`.",
        ["NAME", "SOURCE", "ZONE STATUS", "DNSSEC", "NAMESERVERS"],
        |zone: Zone| {
            [
                zone.name,
                zone.source,
                zone.zone_status,
                zone.dnssec,
                zone.nameservers.join(", "),
            ]
        },
    )
}

async fn get_zone(ctx: &Context, api: &ApiClient, domain: &str) -> Result<()> {
    let response = api.get(&["domains", domain], ()).await?;
    ctx.show(response, |zone: Zone| {
        let mut fields = vec![
            ("id", zone.id),
            ("name", zone.name),
            ("source", zone.source),
            ("zone_status", zone.zone_status),
            ("dnssec", zone.dnssec),
            ("nameservers", zone.nameservers.join(", ")),
            ("created_at", zone.created_at),
        ];
        if let Some(registration) = zone.registration {
            fields.push(("registration", registration.status));
            fields.push(("expires_at", or_dash(registration.expires_at)));
        }
        print_fields(fields)
    })
}

async fn add_zone(ctx: &Context, api: &ApiClient, domain: &str) -> Result<()> {
    #[derive(Deserialize)]
    struct Added {
        id: String,
        name: String,
        nameservers: Vec<String>,
    }

    let response = api.post(&["domains"], json!({ "name": domain })).await?;
    ctx.show(response, |zone: Added| {
        println!("Added {} ({}).", zone.name, zone.id);
        if !zone.nameservers.is_empty() {
            ctx.note(format!("Nameservers: {}", zone.nameservers.join(", ")));
        }
        Ok(())
    })
}

async fn remove_zone(ctx: &Context, api: &ApiClient, domain: &str) -> Result<()> {
    ctx.confirm(format!("Remove domain {domain}?"))?;
    let removed: Named = api.delete(&["domains", domain]).await?;
    ctx.report(
        json!({ "removed": true, "id": removed.id, "name": removed.name }),
        format!("Removed {}.", removed.name),
    )
}

async fn fetch_records(
    api: &ApiClient,
    domain: &str,
    filters: &RecordFilters,
    page: u32,
) -> Result<RecordPage> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Query<'a> {
        #[serde(flatten)]
        filters: &'a RecordFilters,
        page: u32,
        per_page: u16,
    }

    let query = Query {
        filters,
        page,
        per_page: 100,
    };
    api.get(&["domains", domain, "dns"], query).await
}

async fn list_records(
    ctx: &Context,
    api: &ApiClient,
    domain: &str,
    filters: &RecordFilters,
    page: Option<u32>,
) -> Result<()> {
    #[derive(Deserialize)]
    struct Record {
        id: String,
        name: String,
        #[serde(rename = "type")]
        kind: String,
        content: String,
        ttl: u32,
        priority: Option<u16>,
    }

    let RecordPage {
        mut records,
        total_count,
        total_pages,
    } = fetch_records(api, domain, filters, page.unwrap_or(1)).await?;
    if page.is_none() {
        for page in 2..=total_pages {
            records.extend(fetch_records(api, domain, filters, page).await?.records);
        }
    }
    ctx.list(
        records,
        format!("No DNS records found for {domain}."),
        ["ID", "TYPE", "NAME", "CONTENT", "TTL", "PRIORITY"],
        |record: Record| {
            [
                record.id,
                record.kind,
                record.name,
                record.content,
                record.ttl.to_string(),
                or_dash(record.priority),
            ]
        },
    )?;
    if let Some(page) = page
        && total_pages > 1
    {
        ctx.note(format!(
            "Page {page} of {total_pages} ({total_count} total)"
        ));
    }
    Ok(())
}

async fn add_record(ctx: &Context, api: &ApiClient, domain: &str, record: NewRecord) -> Result<()> {
    let text = format!("Created {} record {}.", record.kind, record.name);
    let response: Value = api
        .post(&["domains", domain, "dns"], json!({ "record": record }))
        .await?;
    ctx.report(response, text)
}

async fn remove_record(ctx: &Context, api: &ApiClient, domain: &str, id: &str) -> Result<()> {
    ctx.confirm(format!("Delete DNS record {id} on {domain}?"))?;
    let _: Value = api.delete(&["domains", domain, "dns", id]).await?;
    ctx.report(
        json!({ "deleted": true, "domain": domain, "id": id }),
        format!("Deleted DNS record {id} on {domain}."),
    )
}

async fn import_records(ctx: &Context, api: &ApiClient, domain: &str, file: &Path) -> Result<()> {
    let text = std::fs::read_to_string(file)
        .with_context(|| format!("Couldn't read {}", file.display()))?;
    let (records, skipped) = parse_zone_file(&text, domain);
    for line in &skipped {
        ctx.note(format!("Skipped line {}: {}.", line.line, line.reason));
    }
    ensure!(
        !records.is_empty(),
        "{} has no records to import.",
        file.display()
    );
    let mut response: Value = api
        .post(
            &["domains", domain, "dns", "import"],
            json!({ "records": records }),
        )
        .await?;
    let text = format!("Imported {} record(s) into {domain}.", response["added"]);
    response["skipped"] = json!(skipped);
    ctx.report(response, text)
}

async fn export_records(
    ctx: &Context,
    api: &ApiClient,
    domain: &str,
    file: Option<&Path>,
) -> Result<()> {
    let content: String = api.get(&["domains", domain, "dns", "export"], ()).await?;
    if let Some(file) = file {
        std::fs::write(file, &content)
            .with_context(|| format!("Couldn't write {}", file.display()))?;
        return ctx.report(
            json!({ "domain": domain, "file": file, "bytes": content.len() }),
            format!("Exported DNS zone for {domain} to {}.", file.display()),
        );
    }
    if ctx.globals.json {
        return ctx.report(json!({ "domain": domain, "content": content }), "");
    }
    writeln!(io::stdout(), "{}", content.trim_end())?;
    Ok(())
}
