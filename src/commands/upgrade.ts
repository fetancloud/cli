import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { chmod, mkdtemp, rename, rm, writeFile } from "node:fs/promises";
import { basename, dirname, join } from "node:path";
import { unzipSync } from "fflate";
import { z } from "zod";
import { CliError, getGlobalOptions, isJson, note, printJson } from "#/cli";
import { version as currentVersion } from "#/package.json";
import { readUpdateCache, writeUpdateCache } from "#/store";

const REPO = "fetancloud/cli";
const CHECK_INTERVAL_MS = 24 * 60 * 60 * 1000;

const ReleaseSchema = z.object({
	tag_name: z.string(),
	assets: z.array(
		z.object({
			name: z.string(),
			browser_download_url: z.string(),
		}),
	),
});

export function compareSemver(a: string, b: string) {
	const parse = (raw: string) =>
		raw
			.replace(/^v/, "")
			.split("-")[0]!
			.split(".")
			.map((part) => Number(part) || 0);
	const left = parse(a);
	const right = parse(b);
	for (let index = 0; index < 3; index += 1) {
		const diff = (left[index] ?? 0) - (right[index] ?? 0);
		if (diff !== 0) return diff > 0 ? 1 : -1;
	}
	return 0;
}

export function isStandaloneBinary(execPath = process.execPath) {
	return !/^(node|bun)(\.exe)?$/i.test(basename(execPath.replace(/\\/g, "/")));
}

export function resolveAssetName(
	platform: NodeJS.Platform,
	arch: string,
	musl: boolean,
) {
	const normalizedArch =
		arch === "arm64" ? "arm64" : arch === "x64" ? "x64" : null;
	if (!normalizedArch) {
		throw new CliError(`Unsupported architecture: ${arch}.`);
	}
	if (platform === "darwin") return `fetan-darwin-${normalizedArch}.tar.gz`;
	if (platform === "linux") {
		return `fetan-linux-${normalizedArch}${musl ? "-musl" : ""}.tar.gz`;
	}
	if (platform === "win32" && normalizedArch === "x64") {
		return "fetan-windows-x64.zip";
	}
	throw new CliError(`Unsupported platform: ${platform} (${arch}).`);
}

export function parseChecksum(checksumsText: string, filename: string) {
	const match = checksumsText
		.split(/\r?\n/)
		.map((line) => /^([0-9a-f]{64})\s+\*?(.+)$/i.exec(line.trim()))
		.find(
			(entry) => entry && basename(entry[2]!.replace(/\\/g, "/")) === filename,
		);
	return match ? match[1]!.toLowerCase() : null;
}

function isMuslLinux() {
	if (process.platform !== "linux") return false;
	const result = spawnSync("ldd", ["--version"], { encoding: "utf8" });
	const output = `${result.stdout ?? ""}${result.stderr ?? ""}`;
	return /musl/i.test(output);
}

async function fetchRelease(tag?: string, signal?: AbortSignal) {
	const endpoint = tag
		? `https://api.github.com/repos/${REPO}/releases/tags/${tag.startsWith("v") ? tag : `v${tag}`}`
		: `https://api.github.com/repos/${REPO}/releases/latest`;
	const response = await fetch(endpoint, {
		headers: {
			accept: "application/vnd.github+json",
			"user-agent": `fetan-cli/${currentVersion}`,
		},
		signal,
	});
	if (!response.ok) {
		throw new CliError(
			`Couldn't check releases on GitHub (status ${response.status}).`,
		);
	}
	return ReleaseSchema.parse(await response.json());
}

async function downloadBuffer(url: string) {
	const response = await fetch(url, {
		headers: { "user-agent": `fetan-cli/${currentVersion}` },
	});
	if (!response.ok) {
		throw new CliError(`Download failed with status ${response.status}.`);
	}
	return Buffer.from(await response.arrayBuffer());
}

function extractTarGz(archivePath: string, destinationDir: string) {
	return new Promise<void>((resolve, reject) => {
		const child = spawn("tar", ["-xzf", archivePath, "-C", destinationDir], {
			stdio: ["ignore", "ignore", "pipe"],
		});
		const stderrChunks: Buffer[] = [];
		child.stderr.on("data", (chunk: Buffer) => stderrChunks.push(chunk));
		child.on("error", (error) => {
			reject(new CliError(`Failed to run tar: ${error.message}`));
		});
		child.on("close", (code) => {
			if (code === 0) {
				resolve();
				return;
			}
			const stderr = Buffer.concat(stderrChunks).toString("utf8").trim();
			reject(
				new CliError(
					stderr
						? `Failed to extract archive: ${stderr}`
						: `tar exited with status ${code ?? "unknown"}.`,
				),
			);
		});
	});
}

async function replaceBinary(archiveBytes: Buffer, assetName: string) {
	const targetPath = process.execPath;
	const targetDir = dirname(targetPath);

	if (process.platform === "win32") {
		const entries = unzipSync(new Uint8Array(archiveBytes));
		const exeKey = Object.keys(entries).find(
			(key) => basename(key).toLowerCase() === "fetan.exe",
		);
		const exeBytes = exeKey ? entries[exeKey] : undefined;
		if (!exeBytes) {
			throw new CliError("fetan.exe was not found in the release archive.");
		}
		const staged = `${targetPath}.new`;
		const backup = `${targetPath}.old`;
		await writeFile(staged, exeBytes);
		await rm(backup, { force: true });
		await rename(targetPath, backup);
		await rename(staged, targetPath);
		await rm(backup, { force: true }).catch(() => {});
		return;
	}

	const tmpDir = await mkdtemp(join(targetDir, ".fetan-upgrade-"));
	const archivePath = join(tmpDir, assetName);
	const extracted = join(tmpDir, "fetan");
	await writeFile(archivePath, archiveBytes)
		.then(() => extractTarGz(archivePath, tmpDir))
		.then(() => chmod(extracted, 0o755))
		.then(() => rename(extracted, targetPath))
		.finally(() => rm(tmpDir, { recursive: true, force: true }));
}

export async function upgrade(options: { version?: string; force?: boolean }) {
	const release = await fetchRelease(options.version);
	const latest = release.tag_name.replace(/^v/, "");
	await writeUpdateCache({ checkedAt: Date.now(), latest }).catch(() => {});

	if (!options.force && compareSemver(latest, currentVersion) <= 0) {
		if (isJson()) {
			printJson({
				updated: false,
				currentVersion,
				latestVersion: latest,
			});
			return;
		}
		console.log(`fetan is already up to date (v${currentVersion}).`);
		return;
	}

	if (!isStandaloneBinary()) {
		if (isJson()) {
			printJson({
				updated: false,
				installMethod: "npm",
				currentVersion,
				latestVersion: latest,
				command: "npm install -g @fetan/cli@latest",
			});
			return;
		}
		console.log(
			`Update available (v${currentVersion} -> v${latest}). Installed via npm — run \`npm install -g @fetan/cli@latest\`.`,
		);
		return;
	}

	const assetName = resolveAssetName(
		process.platform,
		process.arch,
		isMuslLinux(),
	);
	const asset = release.assets.find((entry) => entry.name === assetName);
	const checksumsAsset = release.assets.find(
		(entry) => entry.name === "SHA256SUMS.txt",
	);
	if (!asset || !checksumsAsset) {
		throw new CliError(`Release ${release.tag_name} is missing ${assetName}.`);
	}

	note(`Downloading fetan v${latest} (${assetName})`);
	const [archiveBytes, checksumsBuffer] = await Promise.all([
		downloadBuffer(asset.browser_download_url),
		downloadBuffer(checksumsAsset.browser_download_url),
	]);
	const expectedHash = parseChecksum(
		checksumsBuffer.toString("utf8"),
		assetName,
	);
	if (!expectedHash) {
		throw new CliError(`No checksum found for ${assetName} in SHA256SUMS.txt.`);
	}
	const actualHash = createHash("sha256")
		.update(archiveBytes)
		.digest("hex")
		.toLowerCase();
	if (actualHash !== expectedHash) {
		throw new CliError(`Checksum verification failed for ${assetName}.`);
	}

	await replaceBinary(archiveBytes, assetName);
	if (isJson()) {
		printJson({
			updated: true,
			previousVersion: currentVersion,
			version: latest,
		});
		return;
	}
	console.log(`Updated fetan from v${currentVersion} to v${latest}.`);
}

export async function maybeNotifyUpdate(commandName?: string) {
	if (
		isJson() ||
		getGlobalOptions().quiet ||
		process.env.CI ||
		process.env.FETAN_NO_UPDATE_CHECK ||
		!process.stderr.isTTY ||
		commandName === "upgrade"
	) {
		return;
	}
	const cached = await readUpdateCache();
	if (cached && compareSemver(cached.latest, currentVersion) > 0) {
		const command = isStandaloneBinary()
			? "fetan upgrade"
			: "npm install -g @fetan/cli@latest";
		note(
			`\nUpdate available: v${currentVersion} -> v${cached.latest}. Run \`${command}\`.`,
		);
	}
	if (cached && Date.now() - cached.checkedAt < CHECK_INTERVAL_MS) return;
	await fetchRelease(undefined, AbortSignal.timeout(1200))
		.then((release) =>
			writeUpdateCache({
				checkedAt: Date.now(),
				latest: release.tag_name.replace(/^v/, ""),
			}),
		)
		.catch(() => {});
}
