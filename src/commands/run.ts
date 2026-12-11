import { spawn } from "node:child_process";
import { linked } from "#/api";
import { CliError } from "#/cli";
import { resolveEnvMap } from "#/commands/env";

export async function runCommand(command: string[]) {
	const [executable] = command;
	if (!executable) {
		throw new CliError("Pass a command to run, e.g. `fetan run -- npm start`.");
	}
	const { api, applicationId } = await linked();
	const envMap = await resolveEnvMap(api, applicationId);
	const child = spawn(executable, command.slice(1), {
		stdio: "inherit",
		shell: process.platform === "win32",
		env: { ...process.env, ...envMap },
	});

	const onSigint = () => {
		child.kill("SIGINT");
	};
	const onSigterm = () => {
		child.kill("SIGTERM");
	};
	process.on("SIGINT", onSigint);
	process.on("SIGTERM", onSigterm);

	try {
		const code = await new Promise<number | null>((resolve, reject) => {
			child.once("error", (error) => {
				reject(new CliError(`Couldn't run ${executable}: ${error.message}`));
			});
			child.once("close", (exitCode) => {
				resolve(exitCode);
			});
		});
		process.exitCode = code ?? 1;
	} finally {
		process.off("SIGINT", onSigint);
		process.off("SIGTERM", onSigterm);
	}
}
