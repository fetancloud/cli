import { spawn } from "node:child_process";
import { isCancel, password } from "@clack/prompts";
import { type Api, listAllPages, type Page, send, teamContext } from "#/api";
import {
	CliError,
	confirmAction,
	formatBytes,
	isJson,
	note,
	printJson,
	printTable,
} from "#/cli";

type RegistryHost = {
	host: string;
	namespace: string;
};

type RegistryRepository = {
	id: string;
	name: string;
	description: string | null;
	visibility: "private" | "public";
	immutable_tags: boolean;
	path: string;
	image: string;
	created_at: string;
};

type RegistryTag = {
	tag: string;
	digest: string;
	created: string | null;
	pushed_at: string | null;
	size: number;
};

async function resolveRegistryKey(explicitKey?: string) {
	const provided = explicitKey ?? process.env.FETAN_REGISTRY_KEY;
	if (provided) return provided;
	if (!process.stdin.isTTY) {
		throw new CliError("Pass --key or set FETAN_REGISTRY_KEY.");
	}
	const entered = await password({ message: "Registry access key" });
	if (isCancel(entered) || !entered.trim()) {
		throw new CliError("Cancelled.");
	}
	return entered.trim();
}

function listAllRepositories(api: Api, search?: string) {
	return listAllPages((cursor) =>
		send<Page<RegistryRepository>>(
			api.GET("/registry/repositories", {
				params: { query: { cursor, limit: 100, search } },
			}),
		),
	);
}

async function resolveRepository(api: Api, idOrName: string) {
	const repos = await listAllRepositories(api);
	const found = repos.find(
		(repo) => repo.id === idOrName || repo.name === idOrName,
	);
	if (!found) throw new CliError(`Repository ${idOrName} was not found.`);
	return found;
}

function runDockerLogin(host: string, key: string) {
	return new Promise<void>((resolve, reject) => {
		const child = spawn(
			"docker",
			["login", host, "-u", "fetan", "--password-stdin"],
			{ stdio: ["pipe", "inherit", "inherit"] },
		);
		child.stdin.on("error", () => {});
		child.on("error", (error) => {
			reject(new CliError(`Failed to run docker login: ${error.message}`));
		});
		child.on("close", (code) => {
			if (code === 0) {
				resolve();
				return;
			}
			reject(
				new CliError(`docker login exited with status ${code ?? "unknown"}.`),
			);
		});
		child.stdin.end(`${key}\n`);
	});
}

export async function registryLogin(options: { key?: string } = {}) {
	const { api } = await teamContext();
	const key = await resolveRegistryKey(options.key);
	const hostInfo = await send<RegistryHost>(api.GET("/registry/host"));
	await runDockerLogin(hostInfo.host, key);
	if (isJson()) {
		printJson(hostInfo);
		return;
	}
	note(`Push images to ${hostInfo.host}/${hostInfo.namespace}/<repo>:<tag>`);
}

export async function listRegistryRepos(options: { search?: string } = {}) {
	const { api } = await teamContext();
	const repos = await listAllRepositories(api, options.search);
	if (isJson()) {
		printJson(repos);
		return;
	}
	if (repos.length === 0) {
		note(
			"No repositories yet. Create one with `fetan registry create <name>`.",
		);
		return;
	}
	printTable(
		["ID", "NAME", "IMAGE", "VISIBILITY", "CREATED"],
		repos.map((repo) => [
			repo.id,
			repo.name,
			repo.image,
			repo.visibility,
			repo.created_at,
		]),
	);
}

export async function createRegistryRepo(
	name: string,
	options: { description?: string } = {},
) {
	const { api } = await teamContext();
	const created = await send<RegistryRepository>(
		api.POST("/registry/repositories", {
			body: {
				name,
				...(options.description !== undefined
					? { description: options.description }
					: {}),
			},
		}),
	);
	if (isJson()) {
		printJson(created);
		return;
	}
	console.log(`Created ${created.name} (${created.id}).`);
	note(`Push images to ${created.image}:<tag>`);
}

export async function removeRegistryRepo(idOrName: string) {
	const { api } = await teamContext();
	const repo = await resolveRepository(api, idOrName);
	await confirmAction(`Delete repository ${repo.name} (${repo.id})?`);
	const removed = await send<{ id: string; name: string }>(
		api.DELETE("/registry/repositories/{id}", {
			params: { path: { id: repo.id } },
		}),
	);
	if (isJson()) {
		printJson({ deleted: true, id: removed.id, name: removed.name });
		return;
	}
	console.log(`Deleted ${repo.name}.`);
}

export async function listRegistryTags(
	repoIdOrName: string,
	options: { search?: string } = {},
) {
	const { api } = await teamContext();
	const repo = await resolveRepository(api, repoIdOrName);
	const tags = await listAllPages((cursor) =>
		send<Page<RegistryTag>>(
			api.GET("/registry/repositories/{id}/tags", {
				params: {
					path: { id: repo.id },
					query: { cursor, limit: 100, search: options.search },
				},
			}),
		),
	);
	if (isJson()) {
		printJson(tags);
		return;
	}
	if (tags.length === 0) {
		note(`No tags found in ${repo.name}.`);
		return;
	}
	printTable(
		["TAG", "DIGEST", "SIZE", "PUSHED"],
		tags.map((item) => [
			item.tag,
			item.digest,
			formatBytes(item.size),
			item.pushed_at ?? item.created ?? "-",
		]),
	);
}

export async function removeRegistryTag(repoIdOrName: string, tag: string) {
	const { api } = await teamContext();
	const repo = await resolveRepository(api, repoIdOrName);
	await confirmAction(`Delete tag ${repo.name}:${tag}?`);
	const removed = await send<{ id: string; tag: string }>(
		api.DELETE("/registry/repositories/{id}/tags/{tag}", {
			params: { path: { id: repo.id, tag } },
		}),
	);
	if (isJson()) {
		printJson({ deleted: true, id: removed.id, tag: removed.tag });
		return;
	}
	console.log(`Deleted ${repo.name}:${tag}.`);
}
