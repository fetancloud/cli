// Usage: node npm/scripts/stage.mjs <binaries dir> <output dir>
// Expects <binaries dir>/<platform>-<arch>/fetan[.exe] for every target.
import { execFileSync } from "node:child_process";
import { chmodSync, cpSync, mkdirSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

const TARGETS = [
	{ os: "linux", cpu: "x64" },
	{ os: "linux", cpu: "arm64" },
	{ os: "darwin", cpu: "x64" },
	{ os: "darwin", cpu: "arm64" },
	{ os: "win32", cpu: "x64" },
];

const root = resolve(import.meta.dirname, "../..");

function readCrate() {
	const metadata = execFileSync(
		"cargo",
		["metadata", "--no-deps", "--format-version", "1"],
		{ cwd: root, encoding: "utf8" },
	);
	return JSON.parse(metadata).packages[0];
}

function writePackage(dir, manifest) {
	writeFileSync(
		join(dir, "package.json"),
		`${JSON.stringify(manifest, null, "\t")}\n`,
	);
}

const [binariesDir, outDir] = process.argv.slice(2);
if (!binariesDir || !outDir) {
	console.error("Usage: stage.mjs <binaries dir> <output dir>");
	process.exit(1);
}

const crate = readCrate();
const shared = {
	name: "@fetan/cli",
	license: crate.license,
	homepage: crate.homepage,
	repository: { type: "git", url: `git+${crate.repository}.git` },
	publishConfig: { access: "public" },
};

for (const { os, cpu } of TARGETS) {
	const target = `${os}-${cpu}`;
	const binary = os === "win32" ? "fetan.exe" : "fetan";
	const dir = join(outDir, target);
	mkdirSync(join(dir, "bin"), { recursive: true });
	cpSync(join(binariesDir, target, binary), join(dir, "bin", binary));
	// Workflow artifacts lose the executable bit.
	chmodSync(join(dir, "bin", binary), 0o755);
	writePackage(dir, {
		...shared,
		version: `${crate.version}-${target}`,
		description: `Fetan CLI binary for ${target}.`,
		os: [os],
		cpu: [cpu],
		files: ["bin"],
	});
}

const dir = join(outDir, "cli");
mkdirSync(join(dir, "bin"), { recursive: true });
cpSync(join(root, "npm/bin/fetan.mjs"), join(dir, "bin/fetan.mjs"));
for (const file of ["README.md", "LICENSE"]) {
	cpSync(join(root, file), join(dir, file));
}
writePackage(dir, {
	...shared,
	version: crate.version,
	description: crate.description,
	keywords: crate.keywords,
	type: "module",
	bin: { fetan: "bin/fetan.mjs" },
	files: ["bin"],
	engines: { node: ">=22.13" },
	optionalDependencies: Object.fromEntries(
		TARGETS.map(({ os, cpu }) => [
			`@fetan/cli-${os}-${cpu}`,
			`npm:@fetan/cli@${crate.version}-${os}-${cpu}`,
		]),
	),
});
