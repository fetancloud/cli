use anyhow::Result;
use clap::{Subcommand, value_parser};
use serde::Deserialize;
use serde_json::{Number, Value, json};

use crate::api::{Named, find};
use crate::context::{AppScope, Context};
use crate::output::or_dash;

#[derive(Debug, Subcommand)]
pub enum Command {
    /// List volumes
    Ls,
    /// Create a volume
    Create {
        /// Volume name
        #[arg(long)]
        name: String,
        /// Mount path inside the container
        #[arg(long)]
        mount: String,
        /// Volume size in GB
        #[arg(long, value_parser = value_parser!(u32).range(1..))]
        size: u32,
    },
    /// Resize a volume
    Resize {
        /// Volume id or name
        volume: String,
        /// New size in GB
        #[arg(long, value_parser = value_parser!(u32).range(1..))]
        size: u32,
    },
    /// Delete a volume
    Rm {
        /// Volume id or name
        volume: String,
    },
    /// List snapshots for a volume
    Snapshots {
        /// Volume id or name
        volume: String,
    },
    /// Create a snapshot of a volume
    Snapshot {
        /// Volume id or name
        volume: String,
    },
    /// Delete a volume snapshot
    DeleteSnapshot {
        /// Volume id or name
        volume: String,
        /// Snapshot id
        snapshot_id: String,
    },
    /// Restore a volume from a snapshot
    Restore {
        /// Volume id or name
        volume: String,
        /// Snapshot id
        snapshot_id: String,
    },
}

impl Command {
    pub async fn run(self, ctx: &Context) -> Result<()> {
        let app = ctx.app(None).await?;
        match self {
            Self::Ls => list(ctx, &app).await,
            Self::Create { name, mount, size } => create(ctx, &app, &name, &mount, size).await,
            Self::Resize { volume, size } => resize(ctx, &app, &volume, size).await,
            Self::Rm { volume } => remove(ctx, &app, &volume).await,
            Self::Snapshots { volume } => list_snapshots(ctx, &app, &volume).await,
            Self::Snapshot { volume } => create_snapshot(ctx, &app, &volume).await,
            Self::DeleteSnapshot {
                volume,
                snapshot_id,
            } => delete_snapshot(ctx, &app, &volume, &snapshot_id).await,
            Self::Restore {
                volume,
                snapshot_id,
            } => restore(ctx, &app, &volume, &snapshot_id).await,
        }
    }
}

async fn list(ctx: &Context, app: &AppScope) -> Result<()> {
    #[derive(Deserialize)]
    struct Volume {
        id: String,
        name: String,
        size_mb: u32,
        status: String,
        mount_path: String,
        created_at: String,
    }

    ctx.list(
        app.api
            .get(&["applications", &app.id, "volumes"], ())
            .await?,
        "No volumes yet. Create one with `fetan volumes create`.",
        ["ID", "NAME", "SIZE", "MOUNT", "STATUS", "CREATED"],
        |volume: Volume| {
            [
                volume.id,
                volume.name,
                format!("{} GB", f64::from(volume.size_mb) / 1024.0),
                volume.mount_path,
                volume.status,
                volume.created_at,
            ]
        },
    )
}

async fn create(
    ctx: &Context,
    app: &AppScope,
    name: &str,
    mount: &str,
    size_gb: u32,
) -> Result<()> {
    let body = json!({
        "name": name,
        "sizeMb": u64::from(size_gb) * 1024,
        "mountPath": mount,
    });
    let response = app
        .api
        .post(&["applications", &app.id, "volumes"], body)
        .await?;
    ctx.show(response, |volume: Named| {
        println!(
            "Created volume {} ({}) attached to {} at {mount}.",
            volume.name, volume.id, app.id
        );
        Ok(())
    })
}

async fn find_volume(app: &AppScope, id_or_name: &str) -> Result<Named> {
    let volumes: Vec<Value> = app
        .api
        .get(&["applications", &app.id, "volumes"], ())
        .await?;
    find("Volume", &volumes, id_or_name)
}

async fn resize(ctx: &Context, app: &AppScope, volume: &str, size_gb: u32) -> Result<()> {
    let volume = find_volume(app, volume).await?;
    let body = json!({ "sizeMb": u64::from(size_gb) * 1024 });
    let response: Value = app
        .api
        .post(&["volumes", &volume.id, "resize"], body)
        .await?;
    ctx.report(
        response,
        format!("Resized {} to {size_gb} GB.", volume.name),
    )
}

async fn remove(ctx: &Context, app: &AppScope, volume: &str) -> Result<()> {
    let Named { id, name } = find_volume(app, volume).await?;
    ctx.confirm(format!("Delete volume {name} ({id})?"))?;
    let _: Value = app
        .api
        .delete(&["applications", &app.id, "volumes", &id])
        .await?;
    ctx.report(
        json!({ "deleted": true, "id": id, "name": name }),
        format!("Deleted {name}."),
    )
}

async fn list_snapshots(ctx: &Context, app: &AppScope, volume: &str) -> Result<()> {
    #[derive(Deserialize)]
    struct Snapshot {
        id: String,
        kind: String,
        status: String,
        error: Option<String>,
        size_gb: Option<Number>,
        created_at: String,
    }

    let volume = find_volume(app, volume).await?;
    ctx.list(
        app.api
            .get_all(&["volumes", &volume.id, "snapshots"], ())
            .await?,
        format!("No snapshots yet for {}.", volume.name),
        ["ID", "KIND", "STATUS", "SIZE", "ERROR", "CREATED"],
        |snapshot: Snapshot| {
            [
                snapshot.id,
                snapshot.kind,
                snapshot.status,
                or_dash(snapshot.size_gb.map(|size| format!("{size} GB"))),
                or_dash(snapshot.error),
                snapshot.created_at,
            ]
        },
    )
}

async fn create_snapshot(ctx: &Context, app: &AppScope, volume: &str) -> Result<()> {
    #[derive(Deserialize)]
    struct Snapshot {
        id: String,
    }

    let volume = find_volume(app, volume).await?;
    let response = app
        .api
        .post(&["volumes", &volume.id, "snapshots"], ())
        .await?;
    ctx.show(response, |snapshot: Snapshot| {
        println!("Created snapshot {} for {}.", snapshot.id, volume.name);
        Ok(())
    })
}

async fn delete_snapshot(
    ctx: &Context,
    app: &AppScope,
    volume: &str,
    snapshot_id: &str,
) -> Result<()> {
    let volume = find_volume(app, volume).await?;
    ctx.confirm(format!("Delete snapshot {snapshot_id} of {}?", volume.name))?;
    let _: Value = app
        .api
        .delete(&["volumes", &volume.id, "snapshots", snapshot_id])
        .await?;
    ctx.report(
        json!({ "deleted": true, "id": snapshot_id, "volumeId": volume.id }),
        format!("Deleted snapshot {snapshot_id}."),
    )
}

async fn restore(ctx: &Context, app: &AppScope, volume: &str, snapshot_id: &str) -> Result<()> {
    let volume = find_volume(app, volume).await?;
    ctx.confirm(format!(
        "Restore {} from snapshot {snapshot_id}?",
        volume.name
    ))?;
    let response: Value = app
        .api
        .post(
            &["volumes", &volume.id, "snapshots", snapshot_id, "restore"],
            (),
        )
        .await?;
    ctx.report(
        response,
        format!("Restored {} from snapshot {snapshot_id}.", volume.name),
    )
}
