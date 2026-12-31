use std::cell::Cell;
use std::fs::File;
use std::io::{self, IsTerminal, Read};
use std::path::{Path, PathBuf};
use std::process::{ChildStdout, Command, Stdio};

use anyhow::{Context as _, Result, bail, ensure};
use clap::Args;
use flate2::Compression;
use flate2::write::GzEncoder;
use futures_util::{StreamExt, TryStreamExt, stream};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::api::{ApiClient, Named};
use crate::commands::apps::split_tag;
use crate::context::Context;
use crate::error::SilentExit;
use crate::output::format_bytes;
use crate::registry::{Blob, RegistryClient};
use crate::signal::stop_requested;

const INDEX_TYPES: [&str; 2] = [
    "application/vnd.oci.image.index.v1+json",
    "application/vnd.docker.distribution.manifest.list.v2+json",
];
const MANIFEST_TYPES: [&str; 2] = [
    "application/vnd.oci.image.manifest.v1+json",
    "application/vnd.docker.distribution.manifest.v2+json",
];
const GZIP_MAGIC: &[u8] = &[0x1f, 0x8b];
const ZSTD_MAGIC: &[u8] = &[0x28, 0xb5, 0x2f, 0xfd];

#[derive(Debug, Args)]
pub struct PushArgs {
    /// Local Docker image
    image: String,
    /// Target repository[:tag]
    target: Option<String>,
}

/// An image that is ready to upload.
struct Image {
    manifest: Vec<u8>,
    media_type: String,
    blobs: Vec<Blob>,
}

#[derive(Deserialize)]
struct Index {
    manifests: Vec<Descriptor>,
}

#[derive(Deserialize)]
struct Manifest {
    config: Descriptor,
    layers: Vec<Descriptor>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Descriptor {
    media_type: String,
    digest: String,
    size: u64,
}

pub async fn push(ctx: &Context, args: PushArgs) -> Result<()> {
    // Dropping the directory after an interrupt removes the unpacked image.
    let dir = tempfile::tempdir()?;
    tokio::select! {
        () = stop_requested() => Err(SilentExit(130).into()),
        result = push_from(ctx, args, dir.path()) => result,
    }
}

async fn push_from(ctx: &Context, args: PushArgs, dir: &Path) -> Result<()> {
    let (repository, tag) = parse_target(&args.image, args.target.as_deref())?;
    let api = ctx.team().await?;
    let repository = find_or_create_repository(&api, repository).await?;
    let image = {
        let (name, dir) = (args.image.clone(), dir.to_owned());
        tokio::task::spawn_blocking(move || {
            save_image(&name, &dir)?;
            prepare_image(&dir)
        })
        .await??
    };

    let registry = RegistryClient::connect(api, repository.id).await?;
    upload_blobs(ctx, &registry, &image.blobs).await?;
    let digest = digest(&image.manifest);
    registry
        .put_manifest(tag, &image.media_type, image.manifest)
        .await?;
    let reference = format!("{}:{tag}", registry.image);
    ctx.report(
        json!({ "image": reference, "digest": digest }),
        format!("{reference}@{digest}"),
    )
}

/// Returns the repository and tag to push to, which default to those of the local image.
fn parse_target<'a>(image: &'a str, target: Option<&'a str>) -> Result<(&'a str, &'a str)> {
    let (name, _) = image.split_once('@').unwrap_or((image, ""));
    let (name, image_tag) = split_tag(name);
    let (repository, tag) = match target {
        Some(target) => split_tag(target),
        None => (name.rsplit('/').next().unwrap_or(name), None),
    };
    let tag = tag.or(image_tag).unwrap_or("latest");
    ensure!(
        !repository.is_empty() && !tag.is_empty(),
        "The repository and tag can't be empty."
    );
    Ok((repository, tag))
}

async fn find_or_create_repository(api: &ApiClient, name: &str) -> Result<Named> {
    let path = ["registry", "repositories"];
    let repositories: Vec<Named> = api.get_all(&path, [("search", name)]).await?;
    match repositories
        .into_iter()
        .find(|repository| repository.name == name)
    {
        Some(repository) => Ok(repository),
        None => api.post(&path, json!({ "name": name })).await,
    }
}

async fn upload_blobs(ctx: &Context, registry: &RegistryClient, blobs: &[Blob]) -> Result<()> {
    let verbose = !ctx.globals.quiet && !ctx.globals.json;
    let show_total = verbose && io::stderr().is_terminal();
    let total = format_bytes(blobs.iter().map(|blob| blob.size).sum());
    let uploaded = Cell::new(0);
    stream::iter(blobs)
        .map(|blob| {
            let (uploaded, total) = (&uploaded, &total);
            async move {
                let mut previous = 0;
                let is_new = registry
                    .upload(blob, |offset| {
                        uploaded.set(uploaded.get() - previous + offset);
                        previous = offset;
                        if show_total {
                            eprint!("\r{} / {total}\x1b[K", format_bytes(uploaded.get()));
                        }
                    })
                    .await?;
                if verbose && !show_total {
                    let status = if is_new { "uploaded" } else { "exists" };
                    eprintln!("{status} {} ({})", blob.digest, format_bytes(blob.size));
                }
                anyhow::Ok(())
            }
        })
        .buffer_unordered(3)
        .try_collect::<()>()
        .await?;
    if show_total {
        eprintln!();
    }
    Ok(())
}

/// Unpacks a local Docker image into a directory.
fn save_image(image: &str, dir: &Path) -> Result<()> {
    let mut docker = Command::new("docker")
        .args(["image", "save", image])
        .stdout(Stdio::piped())
        .spawn()
        .context("Couldn't run docker")?;
    let unpacked = unpack(docker.stdout.take().expect("stdout is piped"), dir);
    ensure!(docker.wait()?.success(), "`docker image save` failed.");
    unpacked.context("Couldn't unpack the image")
}

fn unpack(mut archive: ChildStdout, dir: &Path) -> io::Result<()> {
    tar::Archive::new(&mut archive).unpack(dir)?;
    // Docker fails if nobody reads the padding at the end.
    io::copy(&mut archive, &mut io::sink())?;
    Ok(())
}

/// Picks the linux/amd64 image and compresses its layers.
fn prepare_image(dir: &Path) -> Result<Image> {
    let index = std::fs::read(dir.join("index.json"))
        .context("The Docker image has no OCI index. Update Docker to version 25 or newer")?;
    let index: Index = serde_json::from_slice(&index)?;
    let mut other_platforms = Vec::new();
    let Some((descriptor, mut bytes)) = find_manifest(dir, index.manifests, &mut other_platforms)?
    else {
        ensure!(
            !other_platforms.is_empty(),
            "No complete image found in the Docker archive."
        );
        bail!(
            "The image is {}; Fetan runs linux/amd64 images.",
            other_platforms.join(", ")
        );
    };

    let Manifest { config, layers } = serde_json::from_slice(&bytes)?;
    let mut manifest: Value = serde_json::from_slice(&bytes)?;
    let mut blobs = vec![stored_blob(dir, config)?];
    let mut changed = false;
    for (index, layer) in layers.into_iter().enumerate() {
        let media_type = gzip_media_type(&layer.media_type);
        let mut blob = stored_blob(dir, layer)?;
        if !is_compressed(&blob.path)? {
            blob = compress(&blob.path)?;
            let layer = &mut manifest["layers"][index];
            layer["mediaType"] = media_type.into();
            layer["digest"] = blob.digest.clone().into();
            layer["size"] = blob.size.into();
            changed = true;
        }
        if blobs.iter().all(|other| other.digest != blob.digest) {
            blobs.push(blob);
        }
    }
    // An unchanged manifest keeps its bytes, and so its digest.
    if changed {
        bytes = serde_json::to_vec(&manifest)?;
    }
    Ok(Image {
        manifest: bytes,
        media_type: match manifest["mediaType"].as_str() {
            Some(media_type) => media_type.to_owned(),
            None => descriptor.media_type,
        },
        blobs,
    })
}

/// Finds the manifest of a complete linux/amd64 image. Docker also lists attestations
/// and platforms it didn't save.
fn find_manifest(
    dir: &Path,
    descriptors: Vec<Descriptor>,
    other_platforms: &mut Vec<String>,
) -> Result<Option<(Descriptor, Vec<u8>)>> {
    #[derive(Deserialize)]
    struct Config {
        #[serde(default)]
        os: String,
        #[serde(default)]
        architecture: String,
    }

    for descriptor in descriptors {
        let path = blob_path(dir, &descriptor.digest)?;
        if !path.exists() {
            continue;
        }
        let bytes = std::fs::read(path)?;
        if INDEX_TYPES.contains(&&*descriptor.media_type) {
            let index: Index = serde_json::from_slice(&bytes)?;
            let found = find_manifest(dir, index.manifests, other_platforms)?;
            if found.is_some() {
                return Ok(found);
            }
            continue;
        }
        if !MANIFEST_TYPES.contains(&&*descriptor.media_type) {
            continue;
        }
        let manifest: Manifest = serde_json::from_slice(&bytes)?;
        let mut complete = true;
        for blob in manifest.layers.iter().chain([&manifest.config]) {
            complete &= blob_path(dir, &blob.digest)?.exists();
        }
        if !complete {
            continue;
        }
        let config = std::fs::read(blob_path(dir, &manifest.config.digest)?)?;
        match serde_json::from_slice(&config)? {
            Config { os, architecture } if os == "linux" && architecture == "amd64" => {
                return Ok(Some((descriptor, bytes)));
            }
            Config { os, .. } if os.is_empty() || os == "unknown" => {}
            Config { os, architecture } => other_platforms.push(format!("{os}/{architecture}")),
        }
    }
    Ok(None)
}

fn stored_blob(dir: &Path, descriptor: Descriptor) -> Result<Blob> {
    Ok(Blob {
        path: blob_path(dir, &descriptor.digest)?,
        digest: descriptor.digest,
        size: descriptor.size,
    })
}

fn blob_path(dir: &Path, digest: &str) -> Result<PathBuf> {
    let hash = digest
        .strip_prefix("sha256:")
        .filter(|hash| hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .with_context(|| format!("Unsupported digest in the image: {digest}."))?;
    Ok(dir.join("blobs/sha256").join(hash))
}

fn is_compressed(path: &Path) -> Result<bool> {
    let mut magic = Vec::new();
    File::open(path)?.take(4).read_to_end(&mut magic)?;
    Ok(magic.starts_with(GZIP_MAGIC) || magic.starts_with(ZSTD_MAGIC))
}

fn compress(path: &Path) -> Result<Blob> {
    let target = path.with_extension("gz");
    let mut encoder = GzEncoder::new(File::create(&target)?, Compression::default());
    io::copy(&mut File::open(path)?, &mut encoder)?;
    encoder.finish()?;

    let mut file = File::open(&target)?;
    let mut hash = Sha256::new();
    let size = io::copy(&mut file, &mut hash)?;
    Ok(Blob {
        digest: format!("sha256:{:x}", hash.finalize()),
        size,
        path: target,
    })
}

fn digest(bytes: &[u8]) -> String {
    format!("sha256:{:x}", Sha256::digest(bytes))
}

fn gzip_media_type(media_type: &str) -> String {
    if !media_type.ends_with(".tar") {
        return media_type.to_owned();
    }
    let separator = if media_type.starts_with("application/vnd.docker.") {
        '.'
    } else {
        '+'
    };
    format!("{media_type}{separator}gzip")
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn put_blob(dir: &Path, media_type: &str, data: &[u8]) -> Value {
        let digest = digest(data);
        fs::create_dir_all(dir.join("blobs/sha256")).unwrap();
        fs::write(blob_path(dir, &digest).unwrap(), data).unwrap();
        json!({ "mediaType": media_type, "digest": digest, "size": data.len() })
    }

    /// Stores an image with one layer and returns its descriptor.
    fn put_image(dir: &Path, platform: (&str, &str), layer: &[u8]) -> Value {
        let config = json!({ "os": platform.0, "architecture": platform.1 });
        let manifest = json!({
            "schemaVersion": 2,
            "config": put_blob(dir, "application/vnd.oci.image.config.v1+json", config.to_string().as_bytes()),
            "layers": [put_blob(dir, "application/vnd.oci.image.layer.v1.tar", layer)],
        });
        put_blob(dir, MANIFEST_TYPES[0], manifest.to_string().as_bytes())
    }

    fn put_index(dir: &Path, manifests: &[Value]) {
        let index = json!({ "manifests": manifests });
        fs::write(dir.join("index.json"), index.to_string()).unwrap();
    }

    #[test]
    fn compresses_layers_and_updates_the_manifest() {
        let dir = tempfile::tempdir().unwrap();
        let descriptor = put_image(dir.path(), ("linux", "amd64"), b"tar bytes");
        put_index(dir.path(), &[descriptor]);

        let image = prepare_image(dir.path()).unwrap();
        let manifest: Value = serde_json::from_slice(&image.manifest).unwrap();
        let [config, layer] = &*image.blobs else {
            panic!("expected a config and a layer");
        };
        assert_eq!(image.media_type, MANIFEST_TYPES[0]);
        assert_eq!(manifest["config"]["digest"], *config.digest);

        let compressed = fs::read(&layer.path).unwrap();
        assert_eq!(layer.digest, digest(&compressed));
        assert_eq!(
            manifest["layers"][0],
            json!({
                "mediaType": "application/vnd.oci.image.layer.v1.tar+gzip",
                "digest": layer.digest,
                "size": compressed.len(),
            })
        );
        let decoder = flate2::read::GzDecoder::new(&*compressed);
        assert_eq!(io::read_to_string(decoder).unwrap(), "tar bytes");
    }

    #[test]
    fn finds_a_complete_amd64_image() {
        let dir = tempfile::tempdir().unwrap();
        let attestation = put_image(dir.path(), ("unknown", "unknown"), b"attestation");
        let arm64 = put_image(dir.path(), ("linux", "arm64"), GZIP_MAGIC);
        let missing = json!({
            "mediaType": MANIFEST_TYPES[0],
            "digest": format!("sha256:{}", "0".repeat(64)),
            "size": 1,
        });
        let mut manifests = vec![attestation, missing];

        put_index(dir.path(), &manifests);
        let err = prepare_image(dir.path()).err().unwrap();
        assert_eq!(
            err.to_string(),
            "No complete image found in the Docker archive."
        );

        manifests.push(arm64);
        put_index(dir.path(), &manifests);
        let err = prepare_image(dir.path()).err().unwrap();
        assert_eq!(
            err.to_string(),
            "The image is linux/arm64; Fetan runs linux/amd64 images."
        );

        let amd64 = put_image(dir.path(), ("linux", "amd64"), GZIP_MAGIC);
        let nested = json!({ "manifests": [amd64] }).to_string();
        manifests.push(put_blob(dir.path(), INDEX_TYPES[0], nested.as_bytes()));
        put_index(dir.path(), &manifests);
        let image = prepare_image(dir.path()).unwrap();
        assert_eq!(amd64["digest"], *digest(&image.manifest));
    }

    #[test]
    fn picks_the_target_repository_and_tag() {
        for (image, target, expected) in [
            ("web", None, ("web", "latest")),
            ("localhost:5000/org/web:v1", None, ("web", "v1")),
            ("web:v1@sha256:abc", None, ("web", "v1")),
            ("web:v1", Some("site"), ("site", "v1")),
            ("web:v1", Some("team/site:v2"), ("team/site", "v2")),
        ] {
            assert_eq!(parse_target(image, target).unwrap(), expected);
        }
        assert!(parse_target("web", Some(":v1")).is_err());
        assert!(parse_target("web", Some("site:")).is_err());
    }
}
