import { mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { homedir } from "node:os";
import { dirname, join } from "node:path";
import { z } from "zod";
import { CliError } from "./cli";

const Credentials = z.object({ token: z.string() });

const Project = z.object({ teamId: z.string(), applicationId: z.string() });

const credentialsPath = () =>
	join(
		process.env.XDG_CONFIG_HOME ?? join(homedir(), ".config"),
		"fetan",
		"auth.json",
	);

const projectPath = () => join(process.cwd(), ".fetan", "project.json");

export async function readToken() {
	return (
		process.env.FETAN_TOKEN ||
		readFile(credentialsPath(), "utf8").then(
			(text) => Credentials.parse(JSON.parse(text)).token,
			() => null,
		)
	);
}

export async function requireToken() {
	const token = await readToken();
	if (!token) throw new CliError("You're not signed in. Run `fetan login`.");
	return token;
}

export async function saveToken(token: string) {
	await mkdir(dirname(credentialsPath()), { recursive: true, mode: 0o700 });
	await writeFile(credentialsPath(), JSON.stringify({ token }), {
		mode: 0o600,
	});
}

export const deleteToken = () => rm(credentialsPath(), { force: true });

export function readProject() {
	return readFile(projectPath(), "utf8").then(
		(text) => Project.parse(JSON.parse(text)),
		() => {
			throw new CliError(
				"This directory isn't linked to an application. Run `fetan link`.",
			);
		},
	);
}

export async function writeProject(project: z.infer<typeof Project>) {
	await mkdir(dirname(projectPath()), { recursive: true });
	await writeFile(projectPath(), `${JSON.stringify(project, null, "\t")}\n`);
}
