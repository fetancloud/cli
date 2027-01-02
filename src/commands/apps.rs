use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context as _, Result};
use clap::{ArgGroup, Args, Subcommand, value_parser};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::fs::File;

use crate::api::{
    ApiClient, Application, ApplicationConfig, Hostnames, Named, Page, PresignedUpload, pick_region,
};
use crate::archive::{UploadCache, create_archive};
use crate::commands::{SIZES, connections, integrations};
use crate::context::Context;
use crate::error::{CliError, transient_gateway_error};
use crate::output::{format_bytes, or_dash, print_fields, print_table};
use crate::prompt;

#[derive(Debug, Subcommand)]
pub enum Command {
    /// List applications in the team
    Ls(ListArgs),
    /// Show application status and instances
    #[command(alias = "get")]
    Status {
        /// Application id or name
        id: Option<String>,
    },
    /// Create a new application
    Create(Box<CreateArgs>),
    /// Pause an application
    Pause {
        /// Application id or name
        id: Option<String>,
    },
    /// Resume a paused application
    Resume {
        /// Application id or name
        id: Option<String>,
    },
    /// Scale an application's workload
    Scale(ScaleArgs),
    /// Change what an application deploys from and how it builds
    Source(SourceArgs),
    /// Delete an application
    Rm {
        /// Application id or name
        id: Option<String>,
    },
}

#[derive(Debug, Args, Serialize)]
pub struct ListArgs {
    /// Filter by name
    #[arg(long)]
    search: Option<String>,
    /// Filter by status
    #[arg(long)]
    status: Option<String>,
    /// Maximum results (default: all)
    #[arg(long, value_parser = value_parser!(u8).range(1..=100))]
    #[serde(skip_serializing_if = "Option::is_none")]
    limit: Option<u8>,
}

#[derive(Debug, Args)]
pub struct CreateArgs {
    /// Application name
    #[arg(long)]
    name: Option<String>,
    /// Choose the public name under fetan.app
    #[arg(long)]
    subdomain: Option<String>,
    /// Connect a database as DATABASE_URL before the first deployment
    #[arg(long, value_name = "DATABASE")]
    connect: Option<String>,
    /// Region id or code
    #[arg(long)]
    region: Option<String>,
    /// What to run: a service has a URL, a worker doesn't
    #[arg(long = "type", default_value = "service", value_parser = ["service", "worker"])]
    kind: String,
    /// Deploy from a container image
    #[arg(long)]
    image: Option<String>,
    /// Instance size
    #[arg(long, default_value = "micro", value_parser = SIZES)]
    size: String,
    /// HTTP port
    #[arg(long, value_parser = value_parser!(u16).range(1..))]
    port: Option<u16>,
    /// Directory to archive
    #[arg(long)]
    dir: Option<PathBuf>,
    /// Start command
    #[arg(long)]
    command: Option<String>,
    /// Build command
    #[arg(long)]
    build_command: Option<String>,
    /// Dockerfile path
    #[arg(long, conflicts_with = "image")]
    dockerfile: Option<String>,
    /// Build this stage of a multi-stage Dockerfile
    #[arg(long, requires = "dockerfile")]
    target: Option<String>,
    /// Create the application without starting a deployment
    #[arg(long)]
    no_deploy: bool,
}

#[derive(Debug, Args)]
pub struct ScaleArgs {
    /// Application id or name
    id: Option<String>,
    /// Minimum replicas
    #[arg(long)]
    min: Option<u32>,
    /// Maximum replicas
    #[arg(long)]
    max: Option<u32>,
    /// Instance size
    #[arg(long, value_parser = SIZES)]
    size: Option<String>,
    /// Workload id or name
    #[arg(long)]
    workload: Option<String>,
}

#[derive(Debug, Args)]
#[command(group(
    ArgGroup::new("change")
        .args(["image", "dir", "git", "target", "dockerfile", "no_dockerfile", "build_command", "watch", "clear_watch"])
        .required(true)
        .multiple(true)
))]
pub struct SourceArgs {
    /// Application id or name
    id: Option<String>,
    /// Deploy from a container image
    #[arg(long, conflicts_with_all = ["dir", "git", "target", "dockerfile", "no_dockerfile", "build_command"])]
    image: Option<String>,
    /// Deploy from an upload of this directory
    #[arg(long)]
    dir: Option<PathBuf>,
    /// Deploy from a connected Git repository
    #[arg(long, conflicts_with = "dir", value_name = "OWNER/REPO")]
    git: Option<String>,
    /// Git installation id from `fetan integrations ls`
    #[arg(long, requires = "git")]
    installation: Option<String>,
    /// Git branch (defaults to the current branch or repository default)
    #[arg(long, requires = "git")]
    branch: Option<String>,
    /// Project directory in the repository (/ for the repository root)
    #[arg(long, requires = "git")]
    root: Option<String>,
    /// Replace Git watch paths with these root-relative globs (repeatable)
    #[arg(long, conflicts_with_all = ["dir", "image", "clear_watch"], value_name = "GLOB", value_parser = clap::builder::NonEmptyStringValueParser::new())]
    watch: Vec<String>,
    /// Deploy on every push to the configured Git branch
    #[arg(long, conflicts_with_all = ["dir", "image"])]
    clear_watch: bool,
    /// Build with this Dockerfile
    #[arg(long)]
    dockerfile: Option<String>,
    /// Build this stage of a multi-stage Dockerfile
    #[arg(long, conflicts_with = "no_dockerfile")]
    target: Option<String>,
    /// Build with FetanBuild instead of a Dockerfile
    #[arg(long, conflicts_with = "dockerfile")]
    no_dockerfile: bool,
    /// Build command
    #[arg(long)]
    build_command: Option<String>,
    /// Wait for this deployment and a running instance
    #[arg(short, long, conflicts_with = "no_deploy")]
    wait: bool,
    /// Save the change without starting a deployment
    #[arg(long)]
    no_deploy: bool,
}

impl Command {
    pub async fn run(self, ctx: &Context) -> Result<()> {
        match self {
            Self::Ls(args) => list(ctx, args).await,
            Self::Status { id } => status(ctx, id).await,
            Self::Create(args) => {
                let api = ctx.team().await?;
                let created = create(ctx, &api, *args).await?;
                let mut text = format!("Created {} ({}).", created.name, created.id);
                if let Some(url) = &created.url {
                    text.push_str(&format!(" {url}"));
                }
                ctx.report(created, text)
            }
            Self::Pause { id } => set_running(ctx, id, "pause", "Paused").await,
            Self::Resume { id } => set_running(ctx, id, "resume", "Resumed").await,
            Self::Scale(args) => scale(ctx, args).await,
            Self::Source(args) => change_source(ctx, args).await,
            Self::Rm { id } => remove(ctx, id).await,
        }
    }
}

async fn list(ctx: &Context, args: ListArgs) -> Result<()> {
    #[derive(Deserialize)]
    struct Item {
        id: String,
        name: String,
        status: String,
        application: ApplicationConfig,
        #[serde(flatten)]
        hostnames: Hostnames,
    }

    let api = ctx.team().await?;
    let apps = if args.limit.is_some() {
        api.get::<Page<Value>>(&["applications"], args).await?.items
    } else {
        api.get_all(&["applications"], args).await?
    };
    ctx.list(
        apps,
        "No applications yet. Create one with `fetan init`.",
        ["ID", "NAME", "STATUS", "TYPE", "URL"],
        |app: Item| {
            let url = or_dash(app.hostnames.url());
            [app.id, app.name, app.status, app.application.kind, url]
        },
    )
}

async fn status_read<T>(mut read: impl AsyncFnMut() -> Result<T>) -> Result<T> {
    match read().await {
        Err(err)
            if transient_gateway_error(&err)
                || matches!(
                    err.downcast_ref::<CliError>(),
                    Some(CliError::Unreachable | CliError::Timeout)
                ) =>
        {
            tokio::time::sleep(Duration::from_millis(250)).await;
            read().await
        }
        result => result,
    }
}

async fn status(ctx: &Context, id: Option<String>) -> Result<()> {
    #[derive(Deserialize)]
    struct Status {
        #[serde(flatten)]
        app: Application,
        instances: Vec<Instance>,
    }
    #[derive(Deserialize)]
    struct Instance {
        name: String,
        workload_name: String,
        status: String,
        node: Option<String>,
        started_at: Option<String>,
    }

    let scope = status_read(async || ctx.app(id.clone()).await).await?;
    let app_path = ["applications", &scope.id];
    let instances_path = ["applications", &scope.id, "instances"];
    let (mut app, instances): (Value, Value) = tokio::try_join!(
        status_read(async || scope.api.get(&app_path, ()).await),
        status_read(async || scope.api.get(&instances_path, ()).await),
    )?;
    app["instances"] = instances;
    ctx.show(app, |Status { app, instances }| {
        let url = or_dash(app.hostnames.url());
        let workload = app.workloads.into_iter().next();
        let replicas = workload
            .as_ref()
            .map(|workload| format!("{}-{}", workload.min_replicas, workload.max_replicas));
        let size = workload.map(|workload| {
            workload
                .size
                .unwrap_or_else(|| format!("{}vCPU/{}MB", workload.vcpu, workload.memory_mb))
        });
        let newer_deployment = app
            .deployment
            .filter(|deployment| app.live_deployment_id.as_ref() != Some(&deployment.id))
            .map(|deployment| {
                let latest = format!("{} ({})", deployment.id, deployment.status);
                ("latest deployment", latest)
            });
        let skipped = app.application.last_skipped_push.map(|push| {
            let reason = match push.reason.as_str() {
                "watch_paths" => "no watched files changed",
                other => other,
            };
            (
                "last skipped push",
                format!(
                    "{} on {} ({reason}, {})",
                    push.sha, push.branch, push.received_at
                ),
            )
        });
        let fields = [
            ("id", app.id),
            ("name", app.name),
            ("status", app.status),
            ("type", app.application.kind),
            ("source", or_dash(app.application.source["type"].as_str())),
            ("url", url),
            ("replicas", or_dash(replicas)),
            ("size", or_dash(size)),
            ("live deployment", or_dash(app.live_deployment_id)),
        ];
        print_fields(fields.into_iter().chain(newer_deployment).chain(skipped))?;
        if instances.is_empty() {
            return Ok(());
        }
        println!();
        print_table(
            ["INSTANCE", "WORKLOAD", "STATUS", "NODE", "STARTED"],
            instances.into_iter().map(|instance| {
                [
                    instance.name,
                    instance.workload_name,
                    instance.status,
                    or_dash(instance.node),
                    or_dash(instance.started_at),
                ]
            }),
        )
    })
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Created {
    pub id: String,
    pub name: String,
    pub url: Option<String>,
    pub deployment_id: Option<String>,
}

pub async fn create(ctx: &Context, api: &ApiClient, args: CreateArgs) -> Result<Created> {
    let is_worker = args.kind == "worker";
    anyhow::ensure!(
        !is_worker || args.subdomain.is_none(),
        "Workers have no public subdomain."
    );
    let dir = args.dir.as_deref().unwrap_or(&ctx.store.cwd);
    let name = match args.name {
        Some(name) => name,
        None => {
            let dir_name = dir.file_name().map(|name| name.to_string_lossy());
            prompt::text("Application name", dir_name.map(|name| name.to_lowercase()))?
        }
    };
    let command = shell_words::split(&args.command.unwrap_or_default())
        .context("--command has an unclosed quote")?;
    let region = pick_region(api, args.region.as_deref()).await?;
    if args.image.is_none() {
        let mut check = json!({"name": name, "type": args.kind});
        if let Some(subdomain) = &args.subdomain {
            check["subdomain"] = subdomain.clone().into();
        }
        let _: Value = api.post(&["applications", "preflight"], check).await?;
    }
    let connections = match args.connect {
        Some(database) => vec![
            json!({"targetId": connections::resolve(api, &database, false).await?, "prefix":"DATABASE"}),
        ],
        None => Vec::new(),
    };
    let source = match args.image {
        Some(image) => image_source(&image),
        None => json!({
            "type": "archive",
            "object": upload_source(ctx, api, &region.id, dir).await?,
            "filename": "source.zip",
            "root_dir": "",
            "build": {
                "command": args.build_command.unwrap_or_default(),
                "builder": match args.dockerfile {
                    Some(path) => dockerfile_builder(path, args.target),
                    None => json!({ "type": "fetanbuild" }),
                },
            },
        }),
    };

    let port = args.port.filter(|_| !is_worker);
    // The plan decides the minimum replicas when they're left out.
    let mut body = json!({
        "regionId": region.id,
        "name": name,
        "type": args.kind,
        "source": source,
        "connections": connections,
        "workload": {
            "size": args.size,
            "spec": {
                "command": command,
                "ports": Vec::from_iter(port.map(|port| json!({ "port": port, "protocol": "http" }))),
                "restart": { "policy": "always" },
            },
            "scale": if is_worker {
                json!([{ "type": "cpu", "target_utilization": 70 }])
            } else {
                json!([{ "type": "http", "target_concurrency": 10 }])
            },
            "maxReplicas": 1,
        },
        "deploy": !args.no_deploy,
    });
    if let Some(subdomain) = args.subdomain {
        body["subdomain"] = subdomain.into();
    }
    if is_worker {
        body["trigger"] = json!({ "type": "always" });
    }
    api.post(&["applications"], body).await
}

fn dockerfile_builder(path: String, target: Option<String>) -> Value {
    let mut builder = json!({ "type": "dockerfile", "path": path });
    if let Some(target) = target {
        builder["target"] = target.into();
    }
    builder
}

fn image_source(reference: &str) -> Value {
    let (name, digest) = match reference.split_once('@') {
        Some((name, digest)) => (name, format!("@{digest}")),
        None => (reference, String::new()),
    };
    let (image, tag) = split_tag(name);
    let tag = tag.unwrap_or("latest");
    json!({ "type": "image", "image": image, "tag": format!("{tag}{digest}") })
}

/// Splits `registry:5000/name:tag`, where the port isn't a tag.
pub fn split_tag(reference: &str) -> (&str, Option<&str>) {
    match reference.rsplit_once(':') {
        Some((name, tag)) if !tag.contains('/') => (name, Some(tag)),
        _ => (reference, None),
    }
}

/// Uploads a directory and returns the name of the stored archive.
pub async fn upload_source(
    ctx: &Context,
    api: &ApiClient,
    region_id: &str,
    dir: &Path,
) -> Result<String> {
    #[derive(Deserialize)]
    struct Upload {
        object: String,
        #[serde(flatten)]
        target: PresignedUpload,
    }

    let archive = create_archive(dir)?;
    let size = archive.as_file().metadata()?.len();
    let team = api.team_id.as_deref().context("Missing upload team")?;
    let mut cache = UploadCache::open(
        &ctx.store.config_dir,
        dir,
        [api.base_url.as_str(), team, region_id],
        &archive,
    )
    .await?;
    if let Some(object) = cache.previous()? {
        #[derive(Deserialize)]
        struct ArchiveInfo {
            size: Option<u64>,
        }
        let info: ArchiveInfo = api
            .get(
                &["uploads"],
                [("regionId", region_id), ("object", object.as_str())],
            )
            .await?;
        if info.size == Some(size) {
            ctx.note("Reusing uploaded source");
            return Ok(object);
        }
    }
    ctx.note(format!("Uploading {}", format_bytes(size)));
    let body = json!({ "regionId": region_id, "filename": "source.zip", "size": size });
    let upload: Upload = api.post(&["uploads"], body).await?;
    api.upload(&upload.target, File::open(archive.path()).await?)
        .await?;
    cache.record(&upload.object)?;
    Ok(upload.object)
}

async fn set_running(ctx: &Context, id: Option<String>, action: &str, done: &str) -> Result<()> {
    let app = ctx.app(id).await?;
    let response = app.api.post(&["applications", &app.id, action], ()).await?;
    ctx.show(response, |app: Named| {
        println!("{done} {}.", app.name);
        Ok(())
    })
}

async fn scale(ctx: &Context, args: ScaleArgs) -> Result<()> {
    let scope = ctx.app(args.id).await?;
    let app = scope.get().await?;
    let workload = app.workload(args.workload.as_deref())?;
    let min = args.min.unwrap_or(workload.min_replicas);
    let max = args.max.unwrap_or(workload.max_replicas);
    let mut body = json!({
        "minReplicas": min,
        "maxReplicas": max,
        "scale": workload.scale,
    });
    let mut text = format!("Updated {}: {min}-{max} replica(s)", workload.name);
    if let Some(size) = args.size.or_else(|| workload.size.clone()) {
        text += &format!(", size {size}");
        body["size"] = size.into();
    }
    let response: Value = scope
        .api
        .put(&["workloads", &workload.id, "scaling"], body)
        .await?;
    ctx.report(response, format!("{text}."))
}

async fn change_source(ctx: &Context, args: SourceArgs) -> Result<()> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Updated {
        deployment_id: Option<String>,
    }

    let scope = ctx.app(args.id).await?;
    let app = scope.get().await?;
    let watch_only = args.git.is_none()
        && args.target.is_none()
        && args.dockerfile.is_none()
        && !args.no_dockerfile
        && args.build_command.is_none()
        && (args.clear_watch || !args.watch.is_empty());
    anyhow::ensure!(
        !watch_only || !args.wait,
        "Watch paths alone do not start a deployment. Omit --wait."
    );
    let mut source = app.application.source.clone();
    if let Some(image) = args.image {
        let mut next = image_source(&image);
        if let Some(credential) = source.get("credential_id") {
            next["credential_id"] = credential.clone();
        }
        source = next;
    } else {
        let (root, mut build) = if source["type"] == "image" {
            (
                json!(""),
                json!({ "command": "", "builder": { "type": "fetanbuild" } }),
            )
        } else {
            (source["root_dir"].take(), source["build"].take())
        };
        if let Some(repository) = args.git {
            source = integrations::source(
                &scope.api,
                &repository,
                args.installation.as_deref(),
                args.branch.as_deref(),
                &source,
            )
            .await?;
        } else if let Some(dir) = args.dir {
            source = json!({
                "type": "archive",
                "object": upload_source(ctx, &scope.api, &app.region_id, &dir).await?,
                "filename": "source.zip",
            });
        } else {
            anyhow::ensure!(
                source["type"] != "image",
                "{} deploys an image. Add --dir or --git to build from source.",
                app.name
            );
        }
        if let Some(command) = args.build_command {
            build["command"] = command.into();
        }
        if let Some(path) = args.dockerfile {
            build["builder"] = dockerfile_builder(path, args.target);
        } else if let Some(target) = args.target {
            let path = build["builder"]["path"].as_str().unwrap_or("Dockerfile");
            build["builder"] = dockerfile_builder(path.to_owned(), Some(target));
        } else if args.no_dockerfile {
            build["builder"] = json!({ "type": "fetanbuild" });
        }
        source["root_dir"] = args
            .root
            .map_or(root, |dir| dir.trim().trim_matches('/').into());
        source["build"] = build;
    }
    if args.clear_watch || !args.watch.is_empty() {
        anyhow::ensure!(
            source["type"] == "git",
            "Watch paths require a Git source. Add --git OWNER/REPO."
        );
        source["watch_paths"] = json!(args.watch);
    }
    let body = json!({ "source": source, "deploy": !args.no_deploy && !watch_only });
    let response: Value = scope.api.patch(&["applications", &app.id], body).await?;
    if args.wait {
        let id = Updated::deserialize(&response)?
            .deployment_id
            .context("Source updated without a deployment. Check `fetan apps status`.")?;
        return super::deploy::follow(ctx, &scope, &app, &id, true).await;
    }
    ctx.show(response, |updated: Updated| {
        match updated.deployment_id {
            Some(id) => println!("Updated {}. Deploying {id}.", app.name),
            None if watch_only => println!("Updated watch paths for {}.", app.name),
            None => println!("Updated {}. Applies on the next deployment.", app.name),
        }
        Ok(())
    })
}

async fn remove(ctx: &Context, id: Option<String>) -> Result<()> {
    let scope = ctx.app(id).await?;
    let Application { id, name, .. } = scope.get().await?;
    ctx.confirm(format!("Delete application {name} ({id})?"))?;
    let _: Value = scope.api.delete(&["applications", &id]).await?;
    if ctx
        .store
        .project()?
        .is_some_and(|project| project.application_id == id)
    {
        ctx.store.unlink_project()?;
    }
    ctx.report(
        json!({ "deleted": true, "id": id, "name": name }),
        format!("Deleted {name}."),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_image_references() {
        for (reference, image, tag) in [
            ("nginx", "nginx", "latest"),
            ("nginx:alpine", "nginx", "alpine"),
            ("localhost:5000/org/app", "localhost:5000/org/app", "latest"),
            ("localhost:5000/org/app:v1", "localhost:5000/org/app", "v1"),
            ("nginx@sha256:abc", "nginx", "latest@sha256:abc"),
            ("nginx:1@sha256:abc", "nginx", "1@sha256:abc"),
        ] {
            let source = json!({ "type": "image", "image": image, "tag": tag });
            assert_eq!(image_source(reference), source);
        }
    }
}
