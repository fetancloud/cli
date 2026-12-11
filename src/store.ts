import { access, mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { homedir } from "node:os";
import { dirname, join } from "node:path";
import { z } from "zod";
import { CliError } from "./cli";

const Credentials = z.object({ token: z.string() });

const Project = z.object({ teamId: z.string(), applicationId: z.string() });

export type ProjectConfig = z.infer<typeof Project>;

const UpdateCache = z.object({
	checkedAt: z.number(),
	latest: z.string(),
});

export type UpdateCache = z.infer<typeof UpdateCache>;

export const configDir = () =>
	join(process.env.XDG_CONFIG_HOME ?? join(homedir(), ".config"), "fetan");

const credentialsPath = () => join(configDir(), "auth.json");

const updateCachePath = () => join(configDir(), "update-check.json");

const localProjectPath = (dir = process.cwd()) =>
	join(dir, ".fetan", "project.json");

export async function findProjectPath(
	dir = process.cwd(),
): Promise<string | null> {
	const candidate = localProjectPath(dir);
	const found = await access(candidate).then(
		() => true,
		() => false,
	);
	if (found) return candidate;
	if (dirname(dir) === dir) return null;
	return findProjectPath(dirname(dir));
}

export async function readStoredToken() {
	return readFile(credentialsPath(), "utf8").then(
		(text) => Credentials.parse(JSON.parse(text)).token,
		() => null,
	);
}

export async function readToken() {
	return process.env.FETAN_TOKEN || (await readStoredToken());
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

export async function readOptionalProject() {
	const path = await findProjectPath();
	if (!path) return null;
	return readFile(path, "utf8").then(
		(text) => Project.parse(JSON.parse(text)),
		() => null,
	);
}

export async function readProject() {
	const project = await readOptionalProject();
	if (!project) {
		throw new CliError(
			"This directory isn't linked to an application. Run `fetan link`.",
		);
	}
	return project;
}

export async function writeProject(project: ProjectConfig) {
	const path = localProjectPath();
	await mkdir(dirname(path), { recursive: true });
	await writeFile(path, `${JSON.stringify(project, null, "\t")}\n`);
}

export async function deleteProject() {
	const path = await findProjectPath();
	if (!path) return false;
	await rm(path, { force: true });
	return true;
}

export async function readUpdateCache() {
	// a missing or corrupt cache just means checking again.
	return readFile(updateCachePath(), "utf8")
		.then((text) => UpdateCache.parse(JSON.parse(text)))
		.catch(() => null);
}

export async function writeUpdateCache(cache: UpdateCache) {
	const path = updateCachePath();
	await mkdir(dirname(path), { recursive: true, mode: 0o700 });
	await writeFile(path, JSON.stringify(cache), { mode: 0o600 });
}
