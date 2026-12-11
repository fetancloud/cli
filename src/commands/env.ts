import { readFile, writeFile } from "node:fs/promises";
import {
	type Api,
	linked,
	listAllPages,
	type Page,
	send,
	teamContext,
} from "#/api";
import {
	CliError,
	confirmAction,
	isJson,
	note,
	printJson,
	printTable,
	readStdin,
} from "#/cli";

export type AppVariable = {
	id: string;
	resource_id: string | null;
	key: string;
	value: string | null;
	sensitive: boolean;
	source: "team" | "application";
	overridden: boolean;
};

export type TeamVariable = {
	id: string;
	resource_id: string | null;
	key: string;
	value: string | null;
	sensitive: boolean;
	link_by_default: boolean;
	linked_count: number;
};

export function parseDotenv(content: string) {
	const entries: { key: string; value: string }[] = [];
	content.split(/\r?\n/).forEach((rawLine) => {
		const trimmed = rawLine.trim();
		if (!trimmed || trimmed.startsWith("#")) return;
		const line = trimmed.startsWith("export ")
			? trimmed.slice(7).trimStart()
			: trimmed;
		const eqIndex = line.indexOf("=");
		if (eqIndex < 1) return;
		const key = line.slice(0, eqIndex).trim();
		const rawValue = line.slice(eqIndex + 1).trim();
		entries.push({ key, value: unquoteDotenvValue(rawValue) });
	});
	return entries;
}

function unquoteDotenvValue(raw: string) {
	if (raw.startsWith('"') && raw.endsWith('"') && raw.length >= 2) {
		return raw
			.slice(1, -1)
			.replace(/\\n/g, "\n")
			.replace(/\\r/g, "\r")
			.replace(/\\"/g, '"')
			.replace(/\\\\/g, "\\");
	}
	if (raw.startsWith("'") && raw.endsWith("'") && raw.length >= 2) {
		return raw.slice(1, -1);
	}
	const commentIndex = raw.indexOf(" #");
	return commentIndex === -1 ? raw : raw.slice(0, commentIndex).trimEnd();
}

export function formatDotenvValue(value: string) {
	if (value === "" || /[\s"'\\#$]/.test(value)) {
		const escaped = value
			.replace(/\\/g, "\\\\")
			.replace(/"/g, '\\"')
			.replace(/\n/g, "\\n")
			.replace(/\r/g, "\\r");
		return `"${escaped}"`;
	}
	return value;
}

async function listTeamVariables(api: Api, search?: string) {
	return listAllPages((cursor) =>
		send<Page<TeamVariable>>(
			api.GET("/variables", {
				params: { query: { cursor, search, limit: 100 } },
			}),
		),
	);
}

export async function resolveEnvMap(api: Api, applicationId: string) {
	const variables = await send<AppVariable[]>(
		api.GET("/applications/{resourceId}/variables", {
			params: { path: { resourceId: applicationId } },
		}),
	);
	const effective = variables.filter((variable) => !variable.overridden);
	const entries = await Promise.all(
		effective.map(async (variable) => {
			if (!variable.sensitive) {
				return [variable.key, variable.value ?? ""] as const;
			}
			const revealed = await send<{ id: string; key: string; value: string }>(
				api.POST("/variables/{id}/reveal", {
					params: { path: { id: variable.id } },
				}),
			);
			return [variable.key, revealed.value] as const;
		}),
	);
	return Object.fromEntries(entries);
}

export async function listVariables(options: {
	team?: boolean;
	search?: string;
}) {
	if (options.team) {
		const { api } = await teamContext();
		const variables = await listTeamVariables(api, options.search);
		if (isJson()) {
			printJson(variables);
			return;
		}
		if (variables.length === 0) {
			note(
				"No team variables yet. Add one with `fetan env set --team KEY=VALUE`.",
			);
			return;
		}
		printTable(
			["KEY", "VALUE", "DEFAULT", "LINKED"],
			variables.map((variable) => [
				variable.key,
				variable.sensitive ? "<hidden>" : (variable.value ?? ""),
				variable.link_by_default ? "yes" : "no",
				String(variable.linked_count),
			]),
		);
		return;
	}
	const { api, applicationId } = await linked();
	const variables = await send<AppVariable[]>(
		api.GET("/applications/{resourceId}/variables", {
			params: { path: { resourceId: applicationId } },
		}),
	);
	const filtered = options.search
		? variables.filter((v) =>
				v.key.toLowerCase().includes(options.search!.toLowerCase()),
			)
		: variables;
	if (isJson()) {
		printJson(filtered);
		return;
	}
	if (filtered.length === 0) {
		note("No variables yet. Add one with `fetan env set KEY=VALUE`.");
		return;
	}
	printTable(
		["KEY", "VALUE", "SOURCE"],
		filtered.map((variable) => [
			variable.key,
			variable.sensitive ? "<hidden>" : (variable.value ?? ""),
			variable.overridden ? "team (overridden)" : variable.source,
		]),
	);
}

async function upsertVariable(
	api: Api,
	input: {
		key: string;
		value: string;
		sensitive: boolean;
		resourceId?: string;
	},
) {
	return send<{ id: string; key: string }>(
		api.POST("/variables", {
			body: {
				key: input.key,
				value: input.value,
				sensitive: input.sensitive,
				resourceId: input.resourceId,
			},
		}),
	);
}

export async function setVariable(
	assignments: string[],
	options: { secret?: boolean; team?: boolean },
) {
	const sensitive = Boolean(options.secret);
	const scope = options.team ? await teamContext() : await linked();
	const resourceId = options.team
		? undefined
		: (scope as Awaited<ReturnType<typeof linked>>).applicationId;

	const pairs = await Promise.all(
		assignments.map(async (assignment) => {
			const separator = assignment.indexOf("=");
			if (separator < 1) {
				throw new CliError(
					`Pass the variable as KEY=VALUE, not ${assignment}.`,
				);
			}
			const key = assignment.slice(0, separator);
			const rawValue = assignment.slice(separator + 1);
			const value =
				rawValue === "-" && assignments.length === 1
					? await readStdin()
					: rawValue;
			return { key, value };
		}),
	);

	const results = await Promise.all(
		pairs.map((pair) =>
			upsertVariable(scope.api, {
				key: pair.key,
				value: pair.value,
				sensitive,
				resourceId,
			}),
		),
	);
	if (isJson()) {
		printJson(results);
		return;
	}
	results.forEach((saved) => console.log(`Set ${saved.key}.`));
}

export async function importVariables(
	file: string,
	options: { secret?: boolean; team?: boolean },
) {
	const content = await readFile(file, "utf8").catch(() => {
		throw new CliError(`Couldn't read ${file}.`);
	});
	const entries = parseDotenv(content);
	if (entries.length === 0) {
		note(`No variables found in ${file}.`);
		return;
	}
	const sensitive = Boolean(options.secret);
	const scope = options.team ? await teamContext() : await linked();
	const resourceId = options.team
		? undefined
		: (scope as Awaited<ReturnType<typeof linked>>).applicationId;

	const results = await Promise.all(
		entries.map((entry) =>
			upsertVariable(scope.api, {
				key: entry.key,
				value: entry.value,
				sensitive,
				resourceId,
			}),
		),
	);
	if (isJson()) {
		printJson(results);
		return;
	}
	console.log(`Imported ${results.length} variable(s) from ${file}.`);
}

export async function pullVariables(
	file: string | undefined,
	options: { stdout?: boolean },
) {
	const { api, applicationId } = await linked();
	const envMap = await resolveEnvMap(api, applicationId);
	if (isJson() && options.stdout) {
		printJson(envMap);
		return;
	}
	const content = `${Object.entries(envMap)
		.map(([key, value]) => `${key}=${formatDotenvValue(value)}`)
		.join("\n")}\n`;
	if (options.stdout) {
		process.stdout.write(content);
		return;
	}
	const target = file ?? ".env.local";
	await writeFile(target, content, { mode: 0o600 });
	if (isJson()) {
		printJson({ file: target, count: Object.keys(envMap).length });
		return;
	}
	console.log(`Wrote ${Object.keys(envMap).length} variable(s) to ${target}.`);
}

export async function removeVariable(key: string, options: { team?: boolean }) {
	if (options.team) {
		const { api } = await teamContext();
		const variables = await listTeamVariables(api, key);
		const target = variables.find((variable) => variable.key === key);
		if (!target) throw new CliError(`Team variable ${key} was not found.`);
		await confirmAction(`Delete team variable ${key}?`);
		const removed = await send<{ id: string; key: string }>(
			api.DELETE("/variables/{id}", { params: { path: { id: target.id } } }),
		);
		if (isJson()) {
			printJson(removed);
			return;
		}
		console.log(`Deleted ${removed.key}.`);
		return;
	}
	const { api, applicationId } = await linked();
	const variables = await send<AppVariable[]>(
		api.GET("/applications/{resourceId}/variables", {
			params: { path: { resourceId: applicationId } },
		}),
	);
	const target = variables.find(
		(variable) => variable.key === key && variable.source === "application",
	);
	if (!target) {
		const teamVar = variables.find((variable) => variable.key === key);
		if (teamVar) {
			throw new CliError(
				`${key} is a team variable. Use \`fetan env unlink ${key}\` or pass \`--team\`.`,
			);
		}
		throw new CliError(`Variable ${key} was not found on this application.`);
	}
	await confirmAction(`Delete ${key}?`);
	const removed = await send<{ id: string; key: string }>(
		api.DELETE("/variables/{id}", { params: { path: { id: target.id } } }),
	);
	if (isJson()) {
		printJson(removed);
		return;
	}
	console.log(`Deleted ${removed.key}.`);
}

export async function linkVariable(key: string) {
	const { api, applicationId } = await linked();
	const teamVariables = await listTeamVariables(api, key);
	const target = teamVariables.find((variable) => variable.key === key);
	if (!target) throw new CliError(`Team variable ${key} was not found.`);
	await send(
		api.POST("/applications/{resourceId}/variables/{variableId}", {
			params: { path: { resourceId: applicationId, variableId: target.id } },
		}),
	);
	if (isJson()) {
		printJson({ linked: true, id: target.id, key });
		return;
	}
	console.log(`Linked ${key}.`);
}

export async function unlinkVariable(key: string) {
	const { api, applicationId } = await linked();
	const teamVariables = await listTeamVariables(api, key);
	const target = teamVariables.find((variable) => variable.key === key);
	if (!target) throw new CliError(`Team variable ${key} was not found.`);
	await send(
		api.DELETE("/applications/{resourceId}/variables/{variableId}", {
			params: { path: { resourceId: applicationId, variableId: target.id } },
		}),
	);
	if (isJson()) {
		printJson({ unlinked: true, id: target.id, key });
		return;
	}
	console.log(`Unlinked ${key}.`);
}
