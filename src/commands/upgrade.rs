use std::collections::VecDeque;
use std::env;
use std::env::consts::{ARCH, OS};
use std::fmt::Write as _;
use std::future::Future;
use std::io::{self, IsTerminal, Write as _};
use std::path::Path;
use std::time::Duration;

use anyhow::{Context as _, Result, ensure};
use clap::Args;
use futures_util::StreamExt;
use reqwest::{Client, Response};
use semver::Version;
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;
use tokio::time::{Instant, MissedTickBehavior, interval, timeout};
use unicode_width::UnicodeWidthStr;

use crate::context::Context;
use crate::error::SilentExit;
use crate::output::{CursorGuard, escape_control};
use crate::signal::stop_requested;

const RELEASES_URL: &str = "https://api.github.com/repos/fetancloud/cli/releases";
const CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
const CHECK_TIMEOUT: Duration = Duration::from_millis(1200);
const FRAME_INTERVAL: Duration = Duration::from_millis(100);
const SPEED_WINDOW: Duration = Duration::from_secs(1);
const SPEED_WARMUP: Duration = Duration::from_millis(200);
const MAX_PREALLOC: u64 = 64 * 1024 * 1024;

const UTF8_SPINNER: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
const ASCII_SPINNER: [&str; 4] = ["|", "/", "-", "\\"];
const PARTIAL_BLOCKS: [char; 7] = ['▏', '▎', '▍', '▌', '▋', '▊', '▉'];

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
    let mut ui = ProgressUi::new(ctx);
    let result = tokio::select! {
        () = stop_requested() => {
            ui.cancel();
            return Err(SilentExit(130).into());
        }
        result = run_upgrade(ctx, &args, &mut ui) => result,
    };
    ui.finish();
    result
}

async fn run_upgrade(ctx: &Context, args: &UpgradeArgs, ui: &mut ProgressUi) -> Result<()> {
    let http = &ctx.api.http;
    let current = current_version();
    let check_label = args
        .version
        .as_ref()
        .map_or_else(|| "latest".to_owned(), |version| format!("v{version}"));
    let release = spin_while(
        ui,
        "Checking",
        &check_label,
        fetch_release(http, args.version.as_ref()),
    )
    .await;
    ui.clear_line();
    let release = release?;

    let target = parse_version(&release.tag_name)?;
    let is_wanted = if args.version.is_some() {
        target != current
    } else {
        target > current
    };
    if !is_wanted && !args.force {
        ui.finish();
        return ctx.report(
            json!({ "updated": false, "currentVersion": current, "latestVersion": target }),
            format!("fetan is already up to date (v{current})."),
        );
    }
    let installer = Installer::current()?;
    if installer != Installer::Script {
        ui.finish();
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

    let label = target_label();
    let asset = asset_name(&label);
    if ui.interactive {
        ui.print_header(&label);
    } else {
        ctx.note(format!("Downloading fetan v{target} ({asset})"));
    }

    let archive_url = match asset_url(&release, &asset) {
        Ok(url) => url,
        Err(err) => return Err(ui.fail_step("Download", err)),
    };
    let (archive, actual_hash) = match download_archive(http, archive_url, ui).await {
        Ok(result) => result,
        Err(err) => return Err(ui.fail_step("Download", err)),
    };

    if let Err(err) = verify_download(http, &release, &asset, &actual_hash, ui).await {
        return Err(ui.fail_step("Verify", err));
    }

    let exe_path = env::current_exe().ok();
    let display_path = exe_path
        .as_deref()
        .map(shorten_home)
        .unwrap_or_else(|| "fetan".to_owned());
    let pending_path = if 14 + display_path.width() < ui.cols() {
        display_path.as_str()
    } else {
        "fetan"
    };
    let install_result = spin_while(ui, "Install", pending_path, async move {
        tokio::task::spawn_blocking(move || {
            let staged = extract_binary(&archive)?;
            self_replace::self_replace(staged.path())
                .context("Couldn't replace the installed binary")
        })
        .await
        .context("Install task panicked")?
    })
    .await;
    if let Err(err) = install_result {
        return Err(ui.fail_step("Install", err));
    }

    if ui.interactive {
        ui.finish_install(&current, &target, &display_path);
        if io::stdout().is_terminal() {
            return Ok(());
        }
    }
    ctx.report(
        json!({ "updated": true, "previousVersion": current, "version": target }),
        format!("Updated fetan from v{current} to v{target}."),
    )
}

async fn verify_download(
    http: &Client,
    release: &Release,
    asset: &str,
    actual_hash: &str,
    ui: &mut ProgressUi,
) -> Result<()> {
    let sums_url = asset_url(release, "SHA256SUMS.txt")?;
    let bytes = spin_while(ui, "Verify", "SHA-256", fetch(http, sums_url)).await?;
    let checksums = String::from_utf8(bytes).context("SHA256SUMS.txt wasn't valid UTF-8")?;
    let expected = find_checksum(&checksums, asset)
        .with_context(|| format!("The release has no valid checksum for {asset}."))?;
    ensure!(
        actual_hash == expected,
        "The checksum of {asset} doesn't match."
    );
    ui.finish_step("Verify", "SHA-256");
    Ok(())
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
    fetch_release_from(http, RELEASES_URL, version).await
}

async fn fetch_release_from(
    http: &Client,
    base_url: &str,
    version: Option<&Version>,
) -> Result<Release> {
    let url = match version {
        Some(version) => format!("{base_url}/tags/v{version}"),
        None => format!("{base_url}/latest"),
    };
    Ok(serde_json::from_slice(&fetch(http, &url).await?)?)
}

fn asset_url<'a>(release: &'a Release, name: &str) -> Result<&'a str> {
    release
        .assets
        .iter()
        .find(|asset| asset.name == name)
        .map(|asset| asset.browser_download_url.as_str())
        .with_context(|| format!("Release {} has no {name}.", release.tag_name))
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

async fn download_archive(
    http: &Client,
    url: &str,
    ui: &mut ProgressUi,
) -> Result<(Vec<u8>, String)> {
    let request = http.get(url).send();
    tokio::pin!(request);
    let mut tick = interval(FRAME_INTERVAL);
    tick.set_missed_tick_behavior(MissedTickBehavior::Skip);

    let response = loop {
        tokio::select! {
            biased;
            result = &mut request => break result,
            _ = tick.tick(), if ui.interactive => ui.draw_download(0, None, 0),
        }
    }
    .and_then(Response::error_for_status)
    .context("Couldn't get the release from GitHub")?;

    let total = response.content_length().filter(|&len| len > 0);
    let mut archive = Vec::with_capacity(total.unwrap_or(0).min(MAX_PREALLOC) as usize);
    let mut hasher = Sha256::new();
    let mut stream = response.bytes_stream();
    let start = Instant::now();
    let mut speed = SpeedTracker::new(start);

    if ui.interactive {
        ui.draw_download(0, total, 0);
        tick.reset();
    }

    loop {
        tokio::select! {
            biased;
            _ = tick.tick(), if ui.interactive => {
                let downloaded = archive.len() as u64;
                let rate = speed.sample(Instant::now(), downloaded);
                ui.draw_download(downloaded, total, rate);
            }
            chunk = stream.next() => match chunk {
                Some(Ok(bytes)) => {
                    hasher.update(&bytes);
                    archive.extend_from_slice(&bytes);
                }
                Some(Err(err)) => return Err(err).context("Download interrupted"),
                None => break,
            },
        }
    }

    ensure!(!archive.is_empty(), "Empty release archive.");
    let final_bytes = archive.len() as u64;
    if let Some(expected) = total {
        ensure!(final_bytes >= expected, "Incomplete download.");
    }
    let avg_rate = speed.average(Instant::now(), final_bytes);
    ui.finish_download(
        final_bytes,
        total.unwrap_or(final_bytes).max(final_bytes),
        avg_rate,
    );
    Ok((archive, format!("{:x}", hasher.finalize())))
}

/// Platform label matching the release archive and installer scripts.
fn target_label() -> String {
    let arch = match ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        arch => arch,
    };
    let os = match OS {
        "macos" => "darwin",
        os => os,
    };
    format!("{os}-{arch}")
}

/// Names the release archive for this platform, as the release workflow does.
fn asset_name(label: &str) -> String {
    if OS == "windows" {
        format!("fetan-{label}.zip")
    } else {
        format!("fetan-{label}.tar.gz")
    }
}

fn find_checksum(checksums: &str, asset: &str) -> Option<String> {
    let mut found = None;
    for line in checksums.lines() {
        let line = line.trim_end_matches('\r');
        let Some((hash, rest)) = line.split_once([' ', '\t']) else {
            continue;
        };
        let name = rest.trim_start_matches([' ', '\t']);
        let name = name.strip_prefix('*').unwrap_or(name);
        if name == asset {
            if found.is_some() || hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            found = Some(hash.to_ascii_lowercase());
        }
    }
    found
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

async fn spin_while<T, F>(ui: &mut ProgressUi, step: &str, detail: &str, future: F) -> T
where
    F: Future<Output = T>,
{
    if !ui.interactive {
        return future.await;
    }
    tokio::pin!(future);
    let mut tick = interval(FRAME_INTERVAL);
    tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            biased;
            result = &mut future => return result,
            _ = tick.tick() => ui.draw_pending(step, detail),
        }
    }
}

struct SpeedTracker {
    start: Instant,
    samples: VecDeque<(Instant, u64)>,
}

impl SpeedTracker {
    fn new(start: Instant) -> Self {
        let mut samples = VecDeque::with_capacity(16);
        samples.push_back((start, 0));
        Self { start, samples }
    }

    fn sample(&mut self, now: Instant, bytes: u64) -> u64 {
        self.samples.push_back((now, bytes));
        while self.samples.len() > 2 && now.duration_since(self.samples[1].0) >= SPEED_WINDOW {
            self.samples.pop_front();
        }
        let &(oldest_time, oldest_bytes) = self.samples.front().expect("always seeded");
        let elapsed = now.duration_since(oldest_time);
        if elapsed < SPEED_WARMUP {
            return 0;
        }
        (bytes.saturating_sub(oldest_bytes) as f64 / elapsed.as_secs_f64()) as u64
    }

    fn average(&self, now: Instant, bytes: u64) -> u64 {
        let elapsed = now.duration_since(self.start).as_secs_f64();
        if elapsed < 0.01 {
            return 0;
        }
        (bytes as f64 / elapsed) as u64
    }
}

#[derive(Clone, Copy)]
struct Style {
    utf8: bool,
    bold: &'static str,
    dim: &'static str,
    cyan: &'static str,
    green: &'static str,
    red: &'static str,
    reset: &'static str,
    ok: &'static str,
    err: &'static str,
    arrow: &'static str,
    dot: &'static str,
    track: &'static str,
    fill: &'static str,
}

impl Style {
    fn new(color: bool, utf8: bool) -> Self {
        Self {
            utf8,
            bold: if color { "\x1b[1m" } else { "" },
            dim: if color { "\x1b[2m" } else { "" },
            cyan: if color { "\x1b[36m" } else { "" },
            green: if color { "\x1b[32m" } else { "" },
            red: if color { "\x1b[31m" } else { "" },
            reset: if color { "\x1b[0m" } else { "" },
            ok: if utf8 { "✓" } else { "+" },
            err: if utf8 { "✗" } else { "x" },
            arrow: if utf8 { "→" } else { "->" },
            dot: if utf8 { "·" } else { "-" },
            track: if utf8 { "─" } else { "-" },
            fill: if utf8 { "█" } else { "#" },
        }
    }

    fn detect() -> Self {
        Self::new(
            env::var_os("NO_COLOR").is_none_or(|value| value.is_empty()),
            detect_utf8(),
        )
    }

    fn spin(self, frame: usize) -> &'static str {
        let frames: &[&str] = if self.utf8 {
            &UTF8_SPINNER
        } else {
            &ASCII_SPINNER
        };
        frames[frame % frames.len()]
    }

    fn header(self, target: &str, cols: usize) -> String {
        if 16 + target.width() < cols {
            format!(
                "\n  {}Fetan CLI{}  {}{}  {}{}\n\n",
                self.bold, self.reset, self.dim, self.dot, target, self.reset
            )
        } else {
            format!("\n  {}Fetan CLI{}\n\n", self.bold, self.reset)
        }
    }

    fn pending_frame(self, step: &str, detail: &str, frame: usize, cols: usize) -> String {
        let spin = self.spin(frame);
        if !detail.is_empty() && 14 + detail.width() < cols {
            format!(
                "\r  {}{spin}{} {step:<8}  {}{detail}{}\x1b[K",
                self.cyan, self.reset, self.dim, self.reset
            )
        } else if 12 < cols {
            format!("\r  {}{spin}{} {step:<8}\x1b[K", self.cyan, self.reset)
        } else {
            format!("\r  {}{spin}{}\x1b[K", self.cyan, self.reset)
        }
    }

    fn done_frame(self, step: &str, detail: &str, cols: usize) -> String {
        if !detail.is_empty() && 14 + detail.width() < cols {
            format!(
                "\r  {}{}{} {step:<8}  {}{detail}{}\x1b[K\n",
                self.green, self.ok, self.reset, self.dim, self.reset
            )
        } else if 12 < cols {
            format!(
                "\r  {}{}{} {step:<8}\x1b[K\n",
                self.green, self.ok, self.reset
            )
        } else {
            format!("\r  {}{}{}\x1b[K\n", self.green, self.ok, self.reset)
        }
    }

    fn error_frame(self, step: &str, reason: &str, cols: usize) -> String {
        let clean = single_line(reason);
        if cols > 14 {
            format!(
                "\r  {}{}{} {step:<8}  {}{clean}{}\x1b[K\n",
                self.red, self.err, self.reset, self.red, self.reset
            )
        } else {
            format!(
                "\r  {}{}{} {}{clean}{}\x1b[K\n",
                self.red, self.err, self.reset, self.red, self.reset
            )
        }
    }

    fn download_frame(
        self,
        indicator: &str,
        downloaded: u64,
        total: Option<u64>,
        rate: u64,
        frame: usize,
        cols: usize,
    ) -> String {
        let mb = format_mb(downloaded);
        let mut out = String::with_capacity(96);
        let _ = write!(out, "\r  {indicator} ");
        let mut used = 4;
        if cols >= 23 {
            out.push_str("Download  ");
            used = 14;
        }

        let total = total.filter(|&total| total > 0);
        if cols < 34 {
            let summary = match total {
                Some(total) => format!(
                    "{:>3}%",
                    ((downloaded as f64 / total as f64).clamp(0.0, 1.0) * 100.0) as u8
                ),
                None => mb,
            };
            let _ = write!(out, "{}{summary}{}\x1b[K", self.bold, self.reset);
            return out;
        }

        let width = if cols >= 67 { 20 } else { 12 };
        if let Some(total) = total {
            let ratio = (downloaded as f64 / total as f64).clamp(0.0, 1.0);
            let pct = format!("{:>3}%", (ratio * 100.0) as u8);
            let _ = write!(
                out,
                "{}  {}{pct}{}",
                self.progress_bar(width, ratio),
                self.bold,
                self.reset
            );
            used += width + 2 + pct.len();
        } else {
            out.push_str(&self.wave_bar(width, frame));
            used += width;
        }

        let mb_col = mb.len().max(7);
        if cols >= 45 && used + 2 + mb_col < cols {
            let _ = write!(out, "  {}{mb:>7}{}", self.dim, self.reset);
            used += 2 + mb_col;
        }
        if cols >= 67 && rate > 0 {
            let speed = format_rate(rate);
            let speed_col = speed.len().max(9);
            if used + 2 + speed_col < cols {
                let _ = write!(out, "  {}{speed:>9}{}", self.dim, self.reset);
            }
        }

        out.push_str("\x1b[K");
        out
    }

    fn install_done_frame(
        self,
        current: &Version,
        target: &Version,
        path: &str,
        cols: usize,
    ) -> String {
        let full_ver = if current != target {
            format!("v{current} {} v{target}", self.arrow)
        } else {
            format!("v{target}")
        };
        let ver = if 14 + full_ver.width() < cols {
            full_ver
        } else {
            format!("v{target}")
        };
        if !path.is_empty() && 16 + ver.width() + path.width() < cols {
            format!(
                "\r  {}{}{} {:<8}  {ver}  {}{path}{}\x1b[K\n",
                self.green, self.ok, self.reset, "Install", self.dim, self.reset
            )
        } else if !path.is_empty() {
            format!(
                "\r  {}{}{} {:<8}  {ver}\x1b[K\n    {}{path}{}\n",
                self.green, self.ok, self.reset, "Install", self.dim, self.reset
            )
        } else {
            format!(
                "\r  {}{}{} {:<8}  {ver}\x1b[K\n",
                self.green, self.ok, self.reset, "Install"
            )
        }
    }

    fn progress_bar(self, width: usize, ratio: f64) -> String {
        let units = (((width * 8) as f64 * ratio).floor() as usize).min(width * 8);
        let full = units / 8;
        let rem = units % 8;
        let mut fill = self.fill.repeat(full);
        let mut tail = width - full;
        if self.utf8 && rem > 0 && tail > 0 {
            fill.push(PARTIAL_BLOCKS[rem - 1]);
            tail -= 1;
        }
        format!(
            "{}{fill}{}{}{}{}",
            self.cyan,
            self.reset,
            self.dim,
            self.track.repeat(tail),
            self.reset
        )
    }

    fn wave_bar(self, width: usize, frame: usize) -> String {
        let (glyph, glyph_width) = if self.utf8 {
            ("▂▅██▅▂", 6)
        } else {
            ("####", 4)
        };
        let span = width.saturating_sub(glyph_width);
        if span == 0 {
            return format!("{}{glyph}{}", self.cyan, self.reset);
        }
        let cycle = span * 2;
        let raw = frame % cycle;
        let pos = if raw > span { cycle - raw } else { raw };
        format!(
            "{}{}{}{}{glyph}{}{}{}{}",
            self.dim,
            self.track.repeat(pos),
            self.reset,
            self.cyan,
            self.reset,
            self.dim,
            self.track.repeat(span - pos),
            self.reset
        )
    }
}

struct ProgressUi {
    interactive: bool,
    style: Style,
    frame: usize,
    cursor: Option<CursorGuard>,
    active_line: bool,
    header_shown: bool,
}

impl ProgressUi {
    fn new(ctx: &Context) -> Self {
        let interactive = !ctx.globals.json
            && !ctx.globals.quiet
            && io::stderr().is_terminal()
            && env::var_os("TERM").is_none_or(|term| term != "dumb");
        Self {
            interactive,
            style: Style::detect(),
            frame: 0,
            cursor: interactive.then(CursorGuard::hide),
            active_line: false,
            header_shown: false,
        }
    }

    fn cols(&self) -> usize {
        stderr_cols()
    }

    fn write(&mut self, text: &str) {
        let mut stderr = io::stderr().lock();
        let _ = stderr.write_all(text.as_bytes());
        let _ = stderr.flush();
    }

    fn print_header(&mut self, target: &str) {
        if !self.interactive {
            return;
        }
        let header = self.style.header(target, self.cols());
        self.write(&header);
        self.header_shown = true;
    }

    fn draw_pending(&mut self, step: &str, detail: &str) {
        if !self.interactive {
            return;
        }
        let line = self
            .style
            .pending_frame(step, detail, self.frame, self.cols());
        self.frame = self.frame.wrapping_add(1);
        self.write(&line);
        self.active_line = true;
    }

    fn draw_download(&mut self, downloaded: u64, total: Option<u64>, rate: u64) {
        if !self.interactive {
            return;
        }
        let indicator = format!(
            "{}{}{}",
            self.style.cyan,
            self.style.spin(self.frame),
            self.style.reset
        );
        let line =
            self.style
                .download_frame(&indicator, downloaded, total, rate, self.frame, self.cols());
        self.frame = self.frame.wrapping_add(1);
        self.write(&line);
        self.active_line = true;
    }

    fn finish_download(&mut self, downloaded: u64, total: u64, rate: u64) {
        if !self.interactive {
            return;
        }
        let indicator = format!("{}{}{}", self.style.green, self.style.ok, self.style.reset);
        let mut line = self.style.download_frame(
            &indicator,
            downloaded,
            Some(total),
            rate,
            self.frame,
            self.cols(),
        );
        line.push('\n');
        self.write(&line);
        self.active_line = false;
    }

    fn finish_step(&mut self, step: &str, detail: &str) {
        if !self.interactive {
            return;
        }
        let line = self.style.done_frame(step, detail, self.cols());
        self.write(&line);
        self.active_line = false;
    }

    fn finish_install(&mut self, current: &Version, target: &Version, path: &str) {
        if !self.interactive {
            return;
        }
        let mut line = self
            .style
            .install_done_frame(current, target, path, self.cols());
        line.push('\n');
        self.write(&line);
        self.active_line = false;
    }

    fn fail_step(&mut self, step: &str, err: anyhow::Error) -> anyhow::Error {
        if !self.interactive {
            return err;
        }
        let mut line = self
            .style
            .error_frame(step, &format!("{err:#}"), self.cols());
        line.push('\n');
        self.write(&line);
        self.active_line = false;
        SilentExit(1).into()
    }

    fn clear_line(&mut self) {
        if self.interactive && self.active_line {
            self.write("\r\x1b[K");
            self.active_line = false;
        }
    }

    fn cancel(&mut self) {
        if self.interactive {
            self.clear_line();
            if self.header_shown {
                self.write("\n");
            }
        }
        self.finish();
    }

    fn finish(&mut self) {
        self.clear_line();
        self.cursor = None;
    }
}

fn stderr_cols() -> usize {
    if let Ok((cols, _)) = crossterm::terminal::size()
        && cols > 0
    {
        return usize::from(cols);
    }
    env::var("COLUMNS")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .filter(|&cols| cols > 0)
        .unwrap_or(80)
}

fn detect_utf8() -> bool {
    for key in ["LC_ALL", "LC_CTYPE", "LANG"] {
        if let Ok(value) = env::var(key)
            && !value.is_empty()
        {
            let lower = value.to_ascii_lowercase();
            return lower.contains("utf-8") || lower.contains("utf8");
        }
    }
    if cfg!(target_os = "macos") {
        return true;
    }
    if cfg!(windows) {
        return env::var_os("WT_SESSION").is_some()
            || env::var_os("TERM_PROGRAM").is_some()
            || env::var_os("ConEmuANSI").is_some();
    }
    false
}

fn shorten_home(path: &Path) -> String {
    let home = if cfg!(windows) {
        env::var_os("USERPROFILE").or_else(|| env::var_os("HOME"))
    } else {
        env::var_os("HOME")
    };
    if let Some(home) = home
        && let Ok(rest) = path.strip_prefix(&home)
    {
        if rest.as_os_str().is_empty() {
            return "~".to_owned();
        }
        return format!("~/{}", rest.display());
    }
    path.display().to_string()
}

fn format_mb(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1_048_576.0)
}

fn format_rate(bytes_per_sec: u64) -> String {
    if bytes_per_sec < 104_858 {
        format!("{:.0} KB/s", bytes_per_sec as f64 / 1024.0)
    } else {
        format!("{:.1} MB/s", bytes_per_sec as f64 / 1_048_576.0)
    }
}

fn single_line(text: &str) -> String {
    escape_control(text)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_server::{Reply, TestServer};

    fn strip_ansi(input: &str) -> String {
        let mut out = String::with_capacity(input.len());
        let mut chars = input.chars().peekable();
        while let Some(c) = chars.next() {
            if c == '\x1b' && chars.peek() == Some(&'[') {
                chars.next();
                for next in chars.by_ref() {
                    if ('@'..='~').contains(&next) {
                        break;
                    }
                }
            } else if c != '\r' {
                out.push(c);
            }
        }
        out
    }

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

    #[test]
    fn parses_checksums_strictly() {
        let hash = "a".repeat(64);
        let upper = "A".repeat(64);
        let manifest = format!(
            "{upper}  fetan-linux-x64.tar.gz\r\n{hash} *fetan-windows-x64.zip\r\n{hash}  fetan-linux-x64.tar.gz.sig\n"
        );
        assert_eq!(
            find_checksum(&manifest, "fetan-linux-x64.tar.gz").as_deref(),
            Some(hash.as_str())
        );
        assert_eq!(
            find_checksum(&manifest, "fetan-windows-x64.zip").as_deref(),
            Some(hash.as_str())
        );
        assert_eq!(find_checksum(&manifest, "fetan-darwin-arm64.tar.gz"), None);

        let dup = format!("{hash}  a.tar.gz\n{hash}  a.tar.gz\n");
        assert_eq!(find_checksum(&dup, "a.tar.gz"), None);
        assert_eq!(find_checksum("not-hex  a.tar.gz\n", "a.tar.gz"), None);
    }

    #[test]
    fn progress_bar_uses_fractional_blocks_and_fixed_width() {
        let utf8 = Style::new(false, true);
        assert_eq!(utf8.progress_bar(20, 0.0), "─".repeat(20));
        assert_eq!(utf8.progress_bar(20, 1.0), "█".repeat(20));
        let mid = utf8.progress_bar(20, 0.50625);
        assert_eq!(mid.width(), 20);
        assert!(mid.contains('▏'));

        let ascii = Style::new(false, false);
        assert_eq!(ascii.progress_bar(20, 0.5), "##########----------");
        for frame in 0..40 {
            assert_eq!(utf8.wave_bar(20, frame).width(), 20);
            assert_eq!(ascii.wave_bar(12, frame).width(), 12);
        }
    }

    #[test]
    fn frames_never_wrap_across_terminal_widths() {
        let styles = [
            Style::new(true, true),
            Style::new(false, true),
            Style::new(false, false),
        ];
        for style in styles {
            for cols in 15..=120 {
                for (downloaded, total, rate) in [
                    (0, Some(4_500_000), 0),
                    (2_250_000, Some(4_500_000), 51_200),
                    (12_500_000, Some(12_500_000), 12_800_000),
                    (125_000_000, Some(125_000_000), 128_000_000),
                    (3_200_000, None, 6_400_000),
                ] {
                    let frame =
                        style.download_frame(style.spin(3), downloaded, total, rate, 3, cols);
                    assert!(!frame.contains('\n'));
                    let visible = strip_ansi(&frame);
                    assert!(
                        visible.width() < cols,
                        "cols={cols} visible={visible:?} width={}",
                        visible.width()
                    );
                }
                let pending = style.pending_frame("Verify", "SHA-256", 2, cols);
                assert!(!pending.contains('\n'));
                assert!(strip_ansi(&pending).width() < cols, "cols={cols}");
            }
        }
    }

    #[test]
    fn no_color_omits_sgr_sequences() {
        let style = Style::new(false, true);
        let header = style.header("linux-x64", 80);
        assert!(!header.contains('\x1b'));
        let frame = style.download_frame(style.ok, 4_194_304, Some(4_194_304), 8_388_608, 0, 80);
        // Only clear-to-EOL (\x1b[K) is allowed, no SGR color sequences.
        let without_clear = frame.replace("\x1b[K", "");
        assert!(!without_clear.contains('\x1b'));
    }

    #[test]
    fn speed_tracker_is_steady_for_constant_rate() {
        let start = Instant::now();
        let mut tracker = SpeedTracker::new(start);
        let bytes_per_sec = 10 * 1_048_576;
        for step in 1..=25 {
            let elapsed = Duration::from_millis(step * 100);
            let rate = tracker.sample(start + elapsed, bytes_per_sec * step / 10);
            if step >= 3 {
                assert!(
                    (rate as i64 - bytes_per_sec as i64).abs() < 200_000,
                    "step={step} rate={rate}"
                );
            }
        }
    }

    #[tokio::test]
    async fn streams_archive_and_hashes_incrementally() {
        let payload = vec![b'f'; 64 * 1024];
        let expected_hash = format!("{:x}", Sha256::digest(&payload));
        let body = payload.clone();
        let server = TestServer::start(move |request| match request.target.as_str() {
            "/latest" => Reply::json(
                200,
                json!({
                    "tag_name": "v0.3.0",
                    "assets": [{ "name": "fetan.tar.gz", "browser_download_url": "" }]
                }),
            ),
            "/fetan.tar.gz" => Reply::new(200, body.clone()),
            _ => Reply::new(404, "not found"),
        })
        .await;

        let http = Client::new();
        let release = fetch_release_from(&http, &server.url(""), None)
            .await
            .unwrap();
        assert_eq!(release.tag_name, "v0.3.0");

        let mut ui = ProgressUi {
            interactive: false,
            style: Style::new(false, true),
            frame: 0,
            cursor: None,
            active_line: false,
            header_shown: false,
        };
        let (downloaded, hash) = download_archive(&http, &server.url("/fetan.tar.gz"), &mut ui)
            .await
            .unwrap();
        assert_eq!(downloaded, payload);
        assert_eq!(hash, expected_hash);
    }

    #[test]
    fn install_done_adapts_to_width_and_version_change() {
        let utf8 = Style::new(false, true);
        let v1: Version = "0.2.3".parse().unwrap();
        let v2: Version = "0.2.4".parse().unwrap();
        let wide = strip_ansi(&utf8.install_done_frame(&v1, &v2, "~/.fetan/bin/fetan", 80));
        assert_eq!(wide, "  ✓ Install   v0.2.3 → v0.2.4  ~/.fetan/bin/fetan\n");

        let narrow = strip_ansi(&utf8.install_done_frame(&v1, &v2, "~/.fetan/bin/fetan", 40));
        assert_eq!(
            narrow,
            "  ✓ Install   v0.2.3 → v0.2.4\n    ~/.fetan/bin/fetan\n"
        );

        let same = strip_ansi(&utf8.install_done_frame(&v2, &v2, "~/.fetan/bin/fetan", 80));
        assert_eq!(same, "  ✓ Install   v0.2.4  ~/.fetan/bin/fetan\n");
    }

    #[tokio::test]
    async fn handles_unknown_length_stream() {
        use tokio::io::AsyncWriteExt;
        use tokio::net::TcpListener;

        let payload = b"chunked-release-payload".to_vec();
        let expected_hash = format!("{:x}", Sha256::digest(&payload));
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let body = payload.clone();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 512];
            let _ = tokio::io::AsyncReadExt::read(&mut stream, &mut buf).await;
            let header =
                "HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\nconnection: close\r\n\r\n";
            stream.write_all(header.as_bytes()).await.unwrap();
            let chunk = format!("{:x}\r\n", body.len());
            stream.write_all(chunk.as_bytes()).await.unwrap();
            stream.write_all(&body).await.unwrap();
            stream.write_all(b"\r\n0\r\n\r\n").await.unwrap();
        });

        let mut ui = ProgressUi {
            interactive: false,
            style: Style::new(false, true),
            frame: 0,
            cursor: None,
            active_line: false,
            header_shown: false,
        };
        let (downloaded, hash) =
            download_archive(&Client::new(), &format!("http://{addr}/a"), &mut ui)
                .await
                .unwrap();
        server.await.unwrap();
        assert_eq!(downloaded, payload);
        assert_eq!(hash, expected_hash);
    }
}
