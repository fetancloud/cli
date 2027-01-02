use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, ensure};
use clap::{Subcommand, value_parser};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::time::sleep;

use crate::context::{AppScope, Context};
use crate::output::{or_dash, print_table};

const WAIT_TIMEOUT: Duration = Duration::from_secs(5 * 60);

#[derive(Debug, Subcommand)]
pub enum Command {
    /// List domains
    Ls,
    /// Add a custom domain or an extra fetan.app subdomain
    Add {
        /// Domain hostname
        #[arg(required_unless_present = "subdomain", conflicts_with = "subdomain")]
        hostname: Option<String>,
        /// Additional name under fetan.app
        #[arg(long)]
        subdomain: Option<String>,
        /// Target port
        #[arg(long, value_parser = value_parser!(u16).range(1..))]
        port: Option<u16>,
    },
    /// Change the application's generated fetan.app hostname
    ///
    /// The old hostname stays as an extra alias unless --drop-old is set.
    Rename {
        /// New name under fetan.app
        subdomain: String,
        /// Take back a name reserved by a deleted app in this team
        #[arg(long)]
        reclaim: bool,
        /// Remove the old hostname instead of keeping it as an alias
        #[arg(long)]
        drop_old: bool,
    },
    /// Check a domain's DNS
    Verify {
        /// Domain hostname
        hostname: String,
        /// Wait until verification completes
        #[arg(long)]
        wait: bool,
    },
    /// Set a domain as the primary domain
    Primary {
        /// Domain hostname
        hostname: String,
    },
    /// Remove a custom domain
    Rm {
        /// Domain hostname
        hostname: String,
    },
}

#[derive(Clone, Deserialize)]
struct Domain {
    id: String,
    hostname: String,
    kind: String,
    primary: bool,
    generated: bool,
    verification: String,
    verification_token: Option<String>,
    certificate: Option<String>,
}

impl Command {
    pub async fn run(self, ctx: &Context) -> Result<()> {
        let app = ctx.app(None).await?;
        match self {
            Self::Ls => list(ctx, &app).await,
            Self::Add {
                hostname: Some(hostname),
                port,
                ..
            } => add(ctx, &app, hostname, port).await,
            Self::Add {
                subdomain, port, ..
            } => {
                let mut body = json!({ "subdomain": subdomain });
                if let Some(port) = port {
                    body["port"] = port.into();
                }
                let domain = app
                    .api
                    .post(&["applications", &app.id, "domains", "subdomains"], body)
                    .await?;
                show_hostname(ctx, domain)
            }
            Self::Rename {
                subdomain,
                reclaim,
                drop_old,
            } => {
                if reclaim {
                    ctx.confirm(format!("Reclaim {subdomain}.fetan.app? The deleted app will have a different URL if restored."))?;
                }
                if drop_old {
                    ctx.confirm("Drop the old fetan.app hostname? It will stop working.")?;
                }
                let body =
                    json!({ "subdomain": subdomain, "reclaim": reclaim, "dropOld": drop_old });
                let domain = app
                    .api
                    .patch(&["applications", &app.id, "domains", "generated"], body)
                    .await?;
                show_hostname(ctx, domain)
            }
            Self::Verify { hostname, wait } => verify(ctx, &app, &hostname, wait).await,
            Self::Primary { hostname } => set_primary(ctx, &app, &hostname).await,
            Self::Rm { hostname } => remove(ctx, &app, &hostname).await,
        }
    }
}

fn show_hostname(ctx: &Context, domain: Value) -> Result<()> {
    ctx.show(domain, |domain: Domain| {
        println!("https://{}", domain.hostname);
        Ok(())
    })
}

async fn list(ctx: &Context, scope: &AppScope) -> Result<()> {
    let path = ["applications", &scope.id, "domains"];
    let (domains, app) = tokio::try_join!(scope.api.get(&path, ()), scope.get())?;
    ctx.show(domains, |domains: Vec<Domain>| {
        if domains.is_empty() {
            ctx.note("No domains yet. Add one with `fetan domains add <hostname>`.");
            return Ok(());
        }
        print_table(
            ["HOSTNAME", "KIND", "VERIFICATION", "CERTIFICATE", "PRIMARY"],
            domains.iter().cloned().map(|domain| {
                [
                    domain.hostname,
                    if domain.generated {
                        "generated".to_owned()
                    } else {
                        domain.kind
                    },
                    domain.verification,
                    or_dash(domain.certificate),
                    if domain.primary { "yes" } else { "" }.to_owned(),
                ]
            }),
        )?;
        for domain in domains {
            if domain.kind == "external" && domain.verification != "verified" {
                ctx.note(format!("\nDNS records for {}:", domain.hostname));
                print_dns_records(domain, app.hostnames.generated.clone())?;
            }
        }
        Ok(())
    })
}

fn print_dns_records(domain: Domain, cname_target: Option<String>) -> Result<()> {
    let challenge = domain.verification_token.map(|token| {
        let name = format!("_fetan-challenge.{}", domain.hostname);
        ["TXT".to_owned(), name, token]
    });
    let cname = cname_target.map(|target| ["CNAME".to_owned(), domain.hostname, target]);
    println!();
    print_table(
        ["TYPE", "NAME", "VALUE"],
        cname.into_iter().chain(challenge),
    )
}

async fn add(ctx: &Context, scope: &AppScope, hostname: String, port: Option<u16>) -> Result<()> {
    #[derive(Serialize)]
    struct NewDomain {
        hostname: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        port: Option<u16>,
    }

    let path = ["applications", &scope.id, "domains"];
    let body = NewDomain { hostname, port };
    let (domain, app) = tokio::try_join!(scope.api.post(&path, body), scope.get())?;
    ctx.show(domain, |domain: Domain| {
        let hostname = domain.hostname.clone();
        println!("Added {hostname}.");
        print_dns_records(domain, app.hostnames.generated)?;
        ctx.note(format!(
            "\nRun `fetan domains verify {hostname}` once its DNS records propagate."
        ));
        Ok(())
    })
}

async fn find_domain(app: &AppScope, hostname: &str) -> Result<Domain> {
    let domains: Vec<Domain> = app
        .api
        .get(&["applications", &app.id, "domains"], ())
        .await?;
    domains
        .into_iter()
        .find(|domain| domain.hostname == hostname)
        .with_context(|| format!("{hostname} isn't on this application."))
}

async fn verify(ctx: &Context, app: &AppScope, hostname: &str, wait: bool) -> Result<()> {
    let id = find_domain(app, hostname).await?.id;
    let path = ["applications", &app.id, "domains", &id, "verify"];
    let mut domain: Value = app.api.post(&path, ()).await?;
    if wait && domain["verification"] == "pending" {
        ctx.note(format!("Waiting for DNS verification for {hostname}..."));
        let deadline = Instant::now() + WAIT_TIMEOUT;
        while domain["verification"] == "pending" {
            ensure!(
                Instant::now() < deadline,
                "Timed out waiting for {hostname}. Check its DNS records with `fetan domains ls`."
            );
            sleep(Duration::from_secs(5)).await;
            domain = app.api.post(&path, ()).await?;
        }
    }
    let failed = domain["verification"] == "failed";
    ctx.show(domain, |domain: Domain| {
        println!("{hostname} is {}.", domain.verification);
        Ok(())
    })?;
    ensure!(!failed, "Verification failed for {hostname}.");
    Ok(())
}

async fn set_primary(ctx: &Context, app: &AppScope, hostname: &str) -> Result<()> {
    let id = find_domain(app, hostname).await?.id;
    let response: Value = app
        .api
        .post(&["applications", &app.id, "domains", &id, "primary"], ())
        .await?;
    ctx.report(response, format!("{hostname} is now the primary domain."))
}

async fn remove(ctx: &Context, app: &AppScope, hostname: &str) -> Result<()> {
    let id = find_domain(app, hostname).await?.id;
    ctx.confirm(format!("Remove domain {hostname}?"))?;
    let _: Value = app
        .api
        .delete(&["applications", &app.id, "domains", &id])
        .await?;
    ctx.report(
        json!({ "removed": true, "id": id, "hostname": hostname }),
        format!("Removed {hostname}."),
    )
}
