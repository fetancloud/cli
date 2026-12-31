#!/usr/bin/env node
import { spawnSync } from "node:child_process";
import { createRequire } from "node:module";

const target = `${process.platform}-${process.arch}`;
const binary = process.platform === "win32" ? "fetan.exe" : "fetan";

function resolveBinary() {
	try {
		return createRequire(import.meta.url).resolve(
			`@fetan/cli-${target}/bin/${binary}`,
		);
	} catch {
		console.error(
			`No Fetan CLI binary for ${target}. If your platform is supported, reinstall @fetan/cli with optional dependencies enabled.`,
		);
		process.exit(1);
	}
}

const result = spawnSync(resolveBinary(), process.argv.slice(2), {
	stdio: "inherit",
	env: { ...process.env, FETAN_INSTALL_METHOD: "npm" },
});

if (result.error) {
	console.error(`Couldn't run the Fetan CLI: ${result.error.message}`);
	process.exit(1);
}
if (result.signal) process.kill(process.pid, result.signal);
process.exit(result.status ?? 1);
