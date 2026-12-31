use std::env;
use std::env::consts::{ARCH, OS};
use std::io::{self, IsTerminal};
use std::path::Path;
use std::time::Duration;

use anyhow::{Context as _, Result, ensure};
use clap::Args;
use reqwest::{Client, Response};
use semver::Version;
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;
use tokio::time::timeout;

use crate::context::Context;

const RELEASES_URL: &str = "https://api.github.com/repos/fetancloud/cli/releases";
const CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
const CHECK_TIMEOUT: Duration = Duration::from_millis(1200);

#[derive(Debug, Args)]
pub struct UpgradeArgs {
    /// Install a specific version
    #[arg(long, value_parser = parse_version)]
    version: Option<Version>,
    /// Reinstall even if already up to date
    #[arg(long)]
    force: bool,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

/// What manages the installed binary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Installer {
    Script,
    Npm,
    Cargo,
}

impl Installer {
    fn detect(exe: &Path) -> Self {
        if exe.iter().any(|part| part == "node_modules") {
            return Self::Npm;
        }
        // Cargo lists what it installed next to its `bin` directory.
        let root = exe.ancestors().nth(2);
        if root.is_some_and(|root| root.join(".crates.toml").exists()) {
            return Self::Cargo;
        }
        Self::Script
    }

    fn current() -> Result<Self> {
        // The npm package starts the binary with this variable.
        if env::var_os("FETAN_INSTALL_METHOD").is_some_and(|method| method == "npm") {
            return Ok(Self::Npm);
        }
        Ok(Self::detect(&env::current_exe()?))
    }

    fn upgrade_command(self) -> &'static str {
        match self {
            Self::Script => "fetan upgrade",
            Self::Npm => "npm install -g @fetan/cli@latest",
            Self::Cargo => "cargo install fetan --locked",
        }
    }
}

pub async fn upgrade(ctx: &Context, args: UpgradeArgs) -> Result<()> {
    let http = &ctx.api.http;
    let current = current_version();
    let release = fetch_release(http, args.version.as_ref()).await?;
    let target = parse_version(&release.tag_name)?;
    let is_wanted = if args.version.is_some() {
        target != current
    } else {
        target > current
    };
    if !is_wanted && !args.force {
        return ctx.report(
            json!({ "updated": false, "currentVersion": current, "latestVersion": target }),
            format!("fetan is already up to date (v{current})."),
        );
    }
    let installer = Installer::current()?;
    if installer != Installer::Script {
        let command = installer.upgrade_command();
        return ctx.report(
            json!({
                "updated": false,
                "currentVersion": current,
                "latestVersion": target,
                "command": command,
            }),
            format!("Update available (v{current} -> v{target}). Run `{command}`."),
        );
    }

    let asset = asset_name();
    ctx.note(format!("Downloading fetan v{target} ({asset})"));
    let (archive, checksums) = tokio::try_join!(
        download(http, &release, &asset),
        download(http, &release, "SHA256SUMS.txt"),
    )?;
    let checksums = String::from_utf8(checksums)?;
    let checksum = find_checksum(&checksums, &asset)
        .with_context(|| format!("The release has no checksum for {asset}."))?;
    ensure!(
        format!("{:x}", Sha256::digest(&archive)) == checksum,
        "The checksum of {asset} doesn't match."
    );
    self_replace::self_replace(extract_binary(&archive)?.path())
        .context("Couldn't replace the installed binary")?;
    ctx.report(
        json!({ "updated": true, "previousVersion": current, "version": target }),
        format!("Updated fetan from v{current} to v{target}."),
    )
}

/// Mentions a newer version, and looks for one once a day.
pub async fn notify(ctx: &Context) {
    if ctx.globals.json
        || ctx.globals.quiet
        || !io::stderr().is_terminal()
        || env::var_os("CI").is_some()
        || env::var_os("FETAN_NO_UPDATE_CHECK").is_some()
    {
        return;
    }
    let check = ctx.store.update_check();
    if let Some((latest, _)) = &check
        && *latest > current_version()
        && let Ok(installer) = Installer::current()
    {
        ctx.note(format!(
            "\nUpdate available: v{} -> v{latest}. Run `{}`.",
            current_version(),
            installer.upgrade_command()
        ));
    }
    if check.is_some_and(|(_, age)| age < CHECK_INTERVAL) {
        return;
    }
    // Being offline is no reason to bother anyone.
    if let Ok(Ok(release)) = timeout(CHECK_TIMEOUT, fetch_release(&ctx.api.http, None)).await
        && let Ok(latest) = parse_version(&release.tag_name)
    {
        let _ = ctx.store.save_update_check(&latest);
    }
}

fn current_version() -> Version {
    env!("CARGO_PKG_VERSION")
        .parse()
        .expect("Cargo checks the version")
}

fn parse_version(version: &str) -> Result<Version, semver::Error> {
    version.trim_start_matches('v').parse()
}

async fn fetch_release(http: &Client, version: Option<&Version>) -> Result<Release> {
    let url = match version {
        Some(version) => format!("{RELEASES_URL}/tags/v{version}"),
        None => format!("{RELEASES_URL}/latest"),
    };
    Ok(serde_json::from_slice(&fetch(http, &url).await?)?)
}

async fn download(http: &Client, release: &Release, name: &str) -> Result<Vec<u8>> {
    let asset = release
        .assets
        .iter()
        .find(|asset| asset.name == name)
        .with_context(|| format!("Release {} has no {name}.", release.tag_name))?;
    fetch(http, &asset.browser_download_url).await
}

async fn fetch(http: &Client, url: &str) -> Result<Vec<u8>> {
    let response = http
        .get(url)
        .send()
        .await
        .and_then(Response::error_for_status)
        .context("Couldn't get the release from GitHub")?;
    Ok(response.bytes().await?.into())
}

/// Names the release archive for this platform, as the release workflow does.
fn asset_name() -> String {
    let arch = match ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        arch => arch,
    };
    match OS {
        "macos" => format!("fetan-darwin-{arch}.tar.gz"),
        "windows" => format!("fetan-windows-{arch}.zip"),
        os => format!("fetan-{os}-{arch}.tar.gz"),
    }
}

fn find_checksum<'a>(checksums: &'a str, asset: &str) -> Option<&'a str> {
    checksums
        .lines()
        .filter_map(|line| line.split_once("  "))
        .find_map(|(checksum, name)| (name == asset).then_some(checksum))
}

#[cfg(not(windows))]
fn extract_binary(archive: &[u8]) -> Result<NamedTempFile> {
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(archive));
    for entry in archive.entries()? {
        let mut entry = entry?;
        if entry.path()? == Path::new("fetan") {
            let mut file = NamedTempFile::new()?;
            io::copy(&mut entry, &mut file)?;
            return Ok(file);
        }
    }
    anyhow::bail!("The release has no fetan binary.")
}

#[cfg(windows)]
fn extract_binary(archive: &[u8]) -> Result<NamedTempFile> {
    let mut archive = zip::ZipArchive::new(io::Cursor::new(archive))?;
    let mut file = NamedTempFile::new()?;
    io::copy(&mut archive.by_name("fetan.exe")?, &mut file)?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_the_installer() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("bin/fetan");
        assert_eq!(Installer::detect(&exe), Installer::Script);
        std::fs::write(dir.path().join(".crates.toml"), "").unwrap();
        assert_eq!(Installer::detect(&exe), Installer::Cargo);
        let exe = Path::new("/usr/lib/node_modules/@fetan/cli-linux-x64/bin/fetan");
        assert_eq!(Installer::detect(exe), Installer::Npm);
    }

    #[cfg(not(windows))]
    #[test]
    fn extracts_the_binary() {
        let encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        let mut archive = tar::Builder::new(encoder);
        for (name, data) in [("README.md", "read me"), ("fetan", "binary")] {
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            archive
                .append_data(&mut header, name, data.as_bytes())
                .unwrap();
        }
        let archive = archive.into_inner().unwrap().finish().unwrap();
        assert_eq!(
            std::fs::read_to_string(extract_binary(&archive).unwrap().path()).unwrap(),
            "binary"
        );
    }
}
