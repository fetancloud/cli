use std::io::{self, Seek, Write};
use std::path::Path;

use anyhow::{Context as _, Result, bail, ensure};
use clap::Subcommand;
use reqwest::Response;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::fs::File;

use crate::api::{ApiClient, Named, PresignedUpload, find, pick_region};
use crate::context::Context;
use crate::output::{format_bytes, print_fields};

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Manage storage buckets
    #[command(subcommand)]
    Buckets(BucketsCommand),
    /// Manage a bucket's access keys
    #[command(subcommand)]
    Keys(KeysCommand),
    /// List objects in a bucket
    Ls {
        /// Bucket id or name
        bucket: String,
        /// Folder to list
        prefix: Option<String>,
        /// Filter by key prefix
        #[arg(long)]
        search: Option<String>,
    },
    /// Copy a file to or from a bucket (fetan://<bucket>/<key>)
    Cp {
        /// Local path, `-` for stdin, or fetan://<bucket>/<key>
        source: String,
        /// Local path, `-` for stdout, or fetan://<bucket>/<key>
        destination: String,
    },
    /// Delete objects or prefixes in a bucket
    Rm {
        /// Bucket id or name
        bucket: String,
        /// Keys or prefixes to delete
        #[arg(required = true)]
        keys: Vec<String>,
        /// Delete everything under the keys
        #[arg(long)]
        prefix: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum BucketsCommand {
    /// List buckets
    Ls {
        /// Filter by name
        #[arg(long)]
        search: Option<String>,
    },
    /// Create a bucket
    Create {
        /// Bucket name
        name: String,
        /// Region id or code
        #[arg(long)]
        region: Option<String>,
    },
    /// Delete a bucket
    Rm {
        /// Bucket id or name
        bucket: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum KeysCommand {
    /// List access keys
    Ls {
        /// Bucket id or name
        bucket: String,
    },
    /// Create an access key
    Create {
        /// Bucket id or name
        bucket: String,
        /// Key name
        #[arg(long)]
        name: String,
        /// What the key may do
        #[arg(long, default_value = "read", value_parser = ["read", "read_write"])]
        permission: String,
    },
    /// Revoke an access key
    Revoke {
        /// Bucket id or name
        bucket: String,
        /// Access key id
        id: String,
    },
}

#[derive(Debug, PartialEq, Eq)]
struct RemotePath<'a> {
    bucket: &'a str,
    key: &'a str,
}

impl Command {
    pub async fn run(self, ctx: &Context) -> Result<()> {
        let api = ctx.team().await?;
        match self {
            Self::Buckets(command) => match command {
                BucketsCommand::Ls { search } => list_buckets(ctx, &api, search).await,
                BucketsCommand::Create { name, region } => {
                    create_bucket(ctx, &api, &name, region).await
                }
                BucketsCommand::Rm { bucket } => remove_bucket(ctx, &api, &bucket).await,
            },
            Self::Keys(command) => match command {
                KeysCommand::Ls { bucket } => list_keys(ctx, &api, &bucket).await,
                KeysCommand::Create {
                    bucket,
                    name,
                    permission,
                } => create_key(ctx, &api, &bucket, &name, &permission).await,
                KeysCommand::Revoke { bucket, id } => revoke_key(ctx, &api, &bucket, &id).await,
            },
            Self::Ls {
                bucket,
                prefix,
                search,
            } => list_objects(ctx, &api, &bucket, prefix, search).await,
            Self::Cp {
                source,
                destination,
            } => match (parse_remote(&source)?, parse_remote(&destination)?) {
                (None, Some(remote)) => upload(ctx, &api, &source, remote).await,
                (Some(remote), None) => download(ctx, &api, remote, &destination).await,
                _ => bail!("Copy between a local path and a remote one: fetan://<bucket>/<key>."),
            },
            Self::Rm {
                bucket,
                keys,
                prefix,
            } => remove_objects(ctx, &api, &bucket, keys, prefix).await,
        }
    }
}

async fn find_bucket(api: &ApiClient, id_or_name: &str) -> Result<Named> {
    let buckets = api.get_all(&["storage", "buckets"], ()).await?;
    find("Bucket", &buckets, id_or_name)
}

async fn list_buckets(ctx: &Context, api: &ApiClient, search: Option<String>) -> Result<()> {
    #[derive(Deserialize)]
    struct Bucket {
        id: String,
        name: String,
        region_code: String,
        usage_bytes: u64,
        usage_objects: u64,
        visibility: String,
    }

    ctx.list(
        api.get_all(&["storage", "buckets"], [("search", search)])
            .await?,
        "No buckets yet. Create one with `fetan storage buckets create <name>`.",
        ["ID", "NAME", "REGION", "OBJECTS", "SIZE", "VISIBILITY"],
        |bucket: Bucket| {
            [
                bucket.id,
                bucket.name,
                bucket.region_code,
                bucket.usage_objects.to_string(),
                format_bytes(bucket.usage_bytes),
                bucket.visibility,
            ]
        },
    )
}

async fn create_bucket(
    ctx: &Context,
    api: &ApiClient,
    name: &str,
    region: Option<String>,
) -> Result<()> {
    let region = pick_region(api, region.as_deref()).await?;
    let body = json!({ "name": name, "region_id": region.id });
    let response = api.post(&["storage", "buckets"], body).await?;
    ctx.show(response, |bucket: Named| {
        println!(
            "Created {} ({}) in {}.",
            bucket.name, bucket.id, region.code
        );
        Ok(())
    })
}

async fn remove_bucket(ctx: &Context, api: &ApiClient, bucket: &str) -> Result<()> {
    let Named { id, name } = find_bucket(api, bucket).await?;
    ctx.confirm(format!("Delete bucket {name} ({id})?"))?;
    let _: Value = api.delete(&["storage", "buckets", &id]).await?;
    ctx.report(
        json!({ "deleted": true, "id": id, "name": name }),
        format!("Deleted {name}."),
    )
}

async fn list_keys(ctx: &Context, api: &ApiClient, bucket: &str) -> Result<()> {
    #[derive(Deserialize)]
    struct Key {
        id: String,
        name: String,
        permission: String,
        access_key_id: String,
        created_at: String,
    }

    let bucket = find_bucket(api, bucket).await?;
    ctx.list(
        api.get_all(&["storage", "buckets", &bucket.id, "keys"], ())
            .await?,
        format!(
            "No keys yet. Create one with `fetan storage keys create {} --name <name>`.",
            bucket.name
        ),
        ["ID", "NAME", "ACCESS KEY ID", "PERMISSION", "CREATED"],
        |key: Key| {
            [
                key.id,
                key.name,
                key.access_key_id,
                key.permission,
                key.created_at,
            ]
        },
    )
}

async fn create_key(
    ctx: &Context,
    api: &ApiClient,
    bucket: &str,
    name: &str,
    permission: &str,
) -> Result<()> {
    #[derive(Deserialize)]
    struct CreatedKey {
        id: String,
        name: String,
        access_key_id: String,
        secret: String,
    }

    let bucket = find_bucket(api, bucket).await?;
    let host: String = api.get(&["storage", "host"], ()).await?;
    let body = json!({ "name": name, "permission": permission });
    let response = api
        .post(&["storage", "buckets", &bucket.id, "keys"], body)
        .await?;
    ctx.show(response, |key: CreatedKey| {
        println!("Created {} ({}).", key.name, key.id);
        print_fields([
            ("access_key_id", key.access_key_id),
            ("secret_key", key.secret),
            ("endpoint", format!("https://{host}")),
        ])?;
        ctx.note("Save the secret key now. It won't be shown again.");
        Ok(())
    })
}

async fn revoke_key(ctx: &Context, api: &ApiClient, bucket: &str, id: &str) -> Result<()> {
    let bucket = find_bucket(api, bucket).await?;
    ctx.confirm(format!("Revoke storage key {id}?"))?;
    let revoked: Named = api
        .delete(&["storage", "buckets", &bucket.id, "keys", id])
        .await?;
    ctx.report(
        json!({ "revoked": true, "id": revoked.id, "name": revoked.name }),
        format!("Revoked {} ({}).", revoked.name, revoked.id),
    )
}

async fn list_objects(
    ctx: &Context,
    api: &ApiClient,
    bucket: &str,
    prefix: Option<String>,
    search: Option<String>,
) -> Result<()> {
    #[derive(Serialize)]
    struct Query {
        prefix: Option<String>,
        search: Option<String>,
    }
    #[derive(Deserialize)]
    #[serde(tag = "kind", rename_all = "lowercase")]
    enum Item {
        Folder {
            prefix: String,
        },
        Object {
            key: String,
            size: u64,
            last_modified: String,
        },
    }

    let bucket = find_bucket(api, bucket).await?;
    let query = Query {
        prefix: prefix.map(|prefix| as_folder(&prefix)),
        search,
    };
    let empty = match &query.prefix {
        Some(prefix) => format!("No objects in {}/{prefix}.", bucket.name),
        None => format!("No objects in {}.", bucket.name),
    };
    ctx.list(
        api.get_all(&["storage", "buckets", &bucket.id, "objects"], query)
            .await?,
        empty,
        ["TYPE", "KEY", "SIZE", "MODIFIED"],
        |item: Item| match item {
            Item::Folder { prefix } => ["dir".to_owned(), prefix, "-".to_owned(), "-".to_owned()],
            Item::Object {
                key,
                size,
                last_modified,
            } => ["file".to_owned(), key, format_bytes(size), last_modified],
        },
    )
}

fn as_folder(prefix: &str) -> String {
    format!("{}/", prefix.trim_end_matches('/'))
}

async fn upload(
    ctx: &Context,
    api: &ApiClient,
    source: &str,
    remote: RemotePath<'_>,
) -> Result<()> {
    /// The API stores empty objects itself and returns no target.
    #[derive(Deserialize)]
    struct Upload {
        #[serde(flatten)]
        target: Option<PresignedUpload>,
    }

    let (label, file) = if source == "-" {
        // The upload needs to know its size up front.
        let mut file = tempfile::tempfile()?;
        io::copy(&mut io::stdin(), &mut file)?;
        file.rewind()?;
        ("stdin", File::from_std(file))
    } else {
        let file = File::open(source).await;
        let file = file.with_context(|| format!("Couldn't read {source}"))?;
        (source, file)
    };
    let size = file.metadata().await?.len();
    let bucket = find_bucket(api, remote.bucket).await?;
    let body = json!({
        "key": remote.key,
        "content_type": content_type(remote.key),
        "size": size,
    });
    let upload: Upload = api
        .post(
            &["storage", "buckets", &bucket.id, "objects", "upload"],
            body,
        )
        .await?;
    if let Some(target) = upload.target {
        api.upload(&target, file).await?;
    }
    ctx.report(
        json!({ "bucket": bucket.name, "key": remote.key, "size": size }),
        format!(
            "Uploaded {label} to fetan://{}/{} ({}).",
            bucket.name,
            remote.key,
            format_bytes(size)
        ),
    )
}

async fn download(
    ctx: &Context,
    api: &ApiClient,
    remote: RemotePath<'_>,
    destination: &str,
) -> Result<()> {
    #[derive(Deserialize)]
    struct Download {
        url: String,
    }

    let bucket = find_bucket(api, remote.bucket).await?;
    let download: Download = api
        .post(
            &["storage", "buckets", &bucket.id, "objects", "download"],
            json!({ "key": remote.key }),
        )
        .await?;
    let response = api
        .http
        .get(download.url)
        .send()
        .await
        .and_then(Response::error_for_status)
        .map_err(reqwest::Error::without_url)
        .context("The download failed")?;
    if destination == "-" {
        write_body(response, &mut io::stdout()).await?;
        return Ok(());
    }

    // An interrupted download must not leave half a file behind.
    let dir = match Path::new(destination).parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir,
        _ => Path::new("."),
    };
    let mut file = tempfile::Builder::new()
        .make_in(dir, |path| std::fs::File::create_new(path))
        .with_context(|| format!("Couldn't write {destination}"))?;
    let size = write_body(response, &mut file).await?;
    file.persist(destination)
        .with_context(|| format!("Couldn't write {destination}"))?;
    ctx.report(
        json!({ "bucket": bucket.name, "key": remote.key, "file": destination, "size": size }),
        format!(
            "Downloaded fetan://{}/{} to {destination} ({}).",
            bucket.name,
            remote.key,
            format_bytes(size)
        ),
    )
}

async fn write_body(mut response: Response, output: &mut impl Write) -> Result<u64> {
    let mut size = 0;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(reqwest::Error::without_url)?
    {
        output.write_all(&chunk)?;
        size += chunk.len() as u64;
    }
    output.flush()?;
    Ok(size)
}

async fn remove_objects(
    ctx: &Context,
    api: &ApiClient,
    bucket: &str,
    keys: Vec<String>,
    are_prefixes: bool,
) -> Result<()> {
    let bucket = find_bucket(api, bucket).await?;
    let count = keys.len();
    let (body, what) = if are_prefixes {
        let prefixes: Vec<_> = keys.iter().map(|prefix| as_folder(prefix)).collect();
        ensure!(
            prefixes.iter().all(|prefix| prefix != "/"),
            "A prefix can't be empty."
        );
        let what = format!("everything under {}", prefixes.join(", "));
        (json!({ "keys": [], "prefixes": prefixes }), what)
    } else {
        let what = format!("{count} object(s)");
        (json!({ "keys": keys, "prefixes": [] }), what)
    };
    ctx.confirm(format!("Delete {what} in {}?", bucket.name))?;
    let mut removed: Value = api
        .post(
            &["storage", "buckets", &bucket.id, "objects", "remove"],
            body,
        )
        .await?;
    removed["deleted"] = true.into();
    ctx.report(removed, format!("Deleted {what} from {}.", bucket.name))
}

/// Reads `fetan://<bucket>/<key>` or `<bucket>:<key>`. Anything else is a local path.
fn parse_remote(path: &str) -> Result<Option<RemotePath<'_>>> {
    let parts = if let Some(rest) = path.strip_prefix("fetan://") {
        rest.split_once('/').unwrap_or((rest, ""))
    } else if path.starts_with(['/', '.']) {
        return Ok(None);
    } else {
        match path.split_once(':') {
            // `C:\file` is a path on Windows, and bucket names are longer.
            Some((bucket, _)) if bucket.len() == 1 => return Ok(None),
            Some(parts) => parts,
            None => return Ok(None),
        }
    };
    let (bucket, key) = parts;
    ensure!(
        !bucket.is_empty() && !key.is_empty(),
        "{path} isn't a remote path. Use fetan://<bucket>/<key>."
    );
    Ok(Some(RemotePath { bucket, key }))
}

fn content_type(key: &str) -> &'static str {
    let extension = Path::new(key)
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default();
    match &*extension.to_ascii_lowercase() {
        "css" => "text/css",
        "csv" => "text/csv",
        "gif" => "image/gif",
        "gz" => "application/gzip",
        "html" => "text/html",
        "jpeg" | "jpg" => "image/jpeg",
        "js" | "mjs" => "application/javascript",
        "json" => "application/json",
        "md" => "text/markdown",
        "pdf" => "application/pdf",
        "png" => "image/png",
        "svg" => "image/svg+xml",
        "txt" => "text/plain",
        "wasm" => "application/wasm",
        "webp" => "image/webp",
        "xml" => "application/xml",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_remote_paths_from_local_ones() {
        for path in [
            r"C:\Users\alice\file.txt",
            "D:/data/archive.zip",
            "/tmp/a:b",
            "./a:b",
            "../file.txt",
            "file.txt",
            "-",
        ] {
            assert_eq!(parse_remote(path).unwrap(), None, "{path}");
        }
        for path in ["fetan://media/dir/file.txt", "media:dir/file.txt"] {
            let expected = RemotePath {
                bucket: "media",
                key: "dir/file.txt",
            };
            assert_eq!(parse_remote(path).unwrap(), Some(expected));
        }
        for path in [
            "fetan://media",
            "fetan://media/",
            "fetan:///key",
            "media:",
            ":key",
        ] {
            assert!(parse_remote(path).is_err(), "{path}");
        }
    }
}
