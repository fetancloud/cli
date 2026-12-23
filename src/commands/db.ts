import { createInterface } from "node:readline/promises";
import { styleText } from "node:util";
import { isCancel, text } from "@clack/prompts";
import {
	type Api,
	failureMessage,
	listAllPages,
	type Page,
	send,
	teamContext,
} from "#/api";
import {
	CliError,
	confirmAction,
	formatBytes,
	isJson,
	note,
	parsePositiveInt,
	pick,
	printJson,
	printTable,
} from "#/cli";

const ENGINES = ["postgres", "mysql"] as const;

type Engine = (typeof ENGINES)[number];

type Region = {
	id: string;
	code: string;
	name: string;
	status: string;
};

type DatabaseSummary = {
	id: string;
	name: string;
	status: string;
	region: { code: string; name: string };
	managedDatabase: {
		engine: Engine;
		deletion_protection: boolean;
	};
};

type DatabaseDetail = {
	id: string;
	name: string;
	status: string;
	host: string | null;
	port: number | null;
	failureReason: string | null;
	region: { code: string; name: string };
	managedDatabase: {
		engine: Engine;
		username: string | null;
		database_name: string | null;
		public: boolean;
		deletion_protection: boolean;
	};
};

type DatabaseCredentials = {
	host: string;
	port: number;
	username: string;
	password: string;
	database: string;
	url: string;
};

type QueryResponse = {
	result: {
		columns: { name: string; type: string }[];
		rows: { cells: { value: unknown }[] }[];
		rowCount: number;
		rowsAffected: number;
		durationMs: number;
		truncated: boolean;
	};
};

type DatabaseBackup = {
	id: string;
	status: string;
	size_bytes?: number | null;
	created_at: string;
};

async function promptText(message: string, defaultValue?: string) {
	if (!process.stdin.isTTY) {
		if (defaultValue) return defaultValue;
		throw new CliError(`Pass a flag for "${message}" in non-interactive mode.`);
	}
	const result = await text({
		message,
		defaultValue,
		placeholder: defaultValue,
	});
	if (isCancel(result) || !result.trim()) {
		throw new CliError("Cancelled.");
	}
	return result.trim();
}

async function listAllDatabases(
	api: Api,
	query?: { search?: string; engine?: string; status?: string },
) {
	return listAllPages((cursor) =>
		send<Page<DatabaseSummary>>(
			api.GET("/databases", {
				params: {
					query: {
						cursor,
						limit: 100,
						search: query?.search,
						engine: query?.engine as never,
						status: query?.status as never,
					},
				},
			}),
		),
	);
}

async function resolveDatabase(api: Api, idOrName: string) {
	const databases = await listAllDatabases(api);
	const found =
		databases.find((entry) => entry.id === idOrName) ??
		databases.find((entry) => entry.name === idOrName);
	if (!found) throw new CliError(`Database ${idOrName} was not found.`);
	return found;
}

function formatCell(value: unknown) {
	if (value === null || value === undefined) return "NULL";
	if (typeof value === "object") return JSON.stringify(value);
	return String(value);
}

function printQueryResult(response: QueryResponse) {
	const { result } = response;
	if (result.columns.length === 0) {
		console.log(
			`${result.rowsAffected} row(s) affected (${result.durationMs}ms)`,
		);
		return;
	}
	if (result.rows.length > 0) {
		printTable(
			result.columns.map((column) => column.name),
			result.rows.map((row) => row.cells.map((cell) => formatCell(cell.value))),
		);
	}
	note(
		`${result.rowCount} row(s) in ${result.durationMs}ms${result.truncated ? " (truncated)" : ""}`,
	);
}

export async function listDatabases(options: {
	search?: string;
	engine?: string;
	status?: string;
}) {
	const { api } = await teamContext();
	const items = await listAllDatabases(api, options);
	if (isJson()) {
		printJson(items);
		return;
	}
	if (items.length === 0) {
		note("No databases yet. Create one with `fetan db create`.");
		return;
	}
	printTable(
		["ID", "NAME", "ENGINE", "REGION", "STATUS"],
		items.map((db) => [
			db.id,
			db.name,
			db.managedDatabase.engine,
			db.region.code,
			db.status,
		]),
	);
}

export async function getDatabase(idOrName: string) {
	const { api } = await teamContext();
	const target = await resolveDatabase(api, idOrName);
	const db = await send<DatabaseDetail>(
		api.GET("/databases/{databaseId}", {
			params: { path: { databaseId: target.id } },
		}),
	);
	if (isJson()) {
		printJson(db);
		return;
	}
	printTable(
		["FIELD", "VALUE"],
		[
			["id", db.id],
			["name", db.name],
			["status", db.status],
			["engine", db.managedDatabase.engine],
			["region", `${db.region.name} (${db.region.code})`],
			["host", db.host ?? "-"],
			["port", db.port !== null ? String(db.port) : "-"],
			["database", db.managedDatabase.database_name ?? "-"],
			["username", db.managedDatabase.username ?? "-"],
			["public", db.managedDatabase.public ? "yes" : "no"],
			[
				"deletion protection",
				db.managedDatabase.deletion_protection ? "enabled" : "disabled",
			],
			...(db.failureReason ? [["failure", db.failureReason]] : []),
		],
	);
}

export async function updateDatabase(
	idOrName: string,
	options: {
		name?: string;
		public?: boolean;
		private?: boolean;
		deletionProtection?: boolean;
	},
) {
	const { api } = await teamContext();
	const target = await resolveDatabase(api, idOrName);
	const body = {
		name: options.name,
		public: options.public ? true : options.private ? false : undefined,
		deletionProtection: options.deletionProtection,
	};
	if (Object.values(body).every((value) => value === undefined)) {
		throw new CliError(
			"Pass at least one option to update (for example --name or --public).",
		);
	}

	const updated = await send<{ id: string; name: string }>(
		api.PATCH("/databases/{databaseId}", {
			params: { path: { databaseId: target.id } },
			body,
		}),
	);
	if (isJson()) {
		printJson(updated);
		return;
	}
	console.log(`Updated ${updated.name ?? target.name} (${updated.id}).`);
}

export async function createDatabase(options: {
	name?: string;
	engine?: string;
	region?: string;
}) {
	const { api } = await teamContext();
	const regions = await send<Region[]>(api.GET("/regions"));

	const name = options.name ?? (await promptText("Database name"));

	const engine = options.engine
		? ENGINES.find((entry) => entry === options.engine)
		: await pick({
				message: "Choose an engine",
				empty: "No database engines available.",
				nonInteractiveHint:
					"Multiple engines available. Pass --engine <engine>.",
				items: [...ENGINES],
				label: (entry) => entry,
			});
	if (!engine) {
		throw new CliError(`--engine must be one of: ${ENGINES.join(", ")}.`);
	}

	const activeRegions = regions.filter((entry) => entry.status === "active");
	const pool = activeRegions.length > 0 ? activeRegions : regions;
	const region = options.region
		? pool.find(
				(entry) => entry.id === options.region || entry.code === options.region,
			)
		: await pick({
				message: "Choose a region",
				empty: "No active regions available.",
				nonInteractiveHint: "Multiple regions found. Pass --region <code>.",
				items: pool,
				label: (entry) => `${entry.name} (${entry.code})`,
			});
	if (!region) throw new CliError(`Region ${options.region} was not found.`);

	const created = await send<{ id: string; name?: string }>(
		api.POST("/databases", {
			body: { name, engine, regionId: region.id },
		}),
	);
	const createdName = created.name ?? name;
	if (isJson()) {
		printJson({ ...created, name: createdName });
		return;
	}
	console.log(`Created ${createdName} (${created.id}).`);
}

export async function removeDatabase(idOrName: string) {
	const { api } = await teamContext();
	const db = await resolveDatabase(api, idOrName);
	await confirmAction(`Delete database ${db.name} (${db.id})?`);
	await send(
		api.DELETE("/databases/{databaseId}", {
			params: { path: { databaseId: db.id } },
		}),
	);
	if (isJson()) {
		printJson({ deleted: true, id: db.id, name: db.name });
		return;
	}
	console.log(`Deleted ${db.name}.`);
}

export async function databaseCredentials(
	idOrName: string,
	options: { rotate?: boolean },
) {
	const { api } = await teamContext();
	const db = await resolveDatabase(api, idOrName);
	if (options.rotate) {
		await confirmAction(`Rotate credentials for ${db.name} (${db.id})?`);
	}
	const credentials = options.rotate
		? await send<DatabaseCredentials>(
				api.POST("/databases/{databaseId}/credentials/rotate", {
					params: { path: { databaseId: db.id } },
				}),
			)
		: await send<DatabaseCredentials>(
				api.GET("/databases/{databaseId}/credentials", {
					params: { path: { databaseId: db.id } },
				}),
			);
	if (isJson()) {
		printJson(credentials);
		return;
	}
	printTable(
		["FIELD", "VALUE"],
		[
			["host", credentials.host],
			["port", String(credentials.port)],
			["username", credentials.username],
			["password", credentials.password],
			["database", credentials.database],
			["url", credentials.url],
		],
	);
}

export async function connectDatabase(
	idOrName: string,
	options: { sql?: string; write?: boolean; limit?: string },
) {
	const limit =
		options.limit !== undefined
			? parsePositiveInt(options.limit, "--limit")
			: 100;
	const readOnly = !options.write;

	const { api } = await teamContext();
	const target = await resolveDatabase(api, idOrName);

	if (options.sql !== undefined) {
		const response = await send<QueryResponse>(
			api.POST("/databases/{databaseId}/query", {
				params: { path: { databaseId: target.id } },
				body: { sql: options.sql, readOnly, limit },
			}),
		);
		if (isJson()) {
			printJson(response);
			return;
		}
		printQueryResult(response);
		return;
	}

	if (!process.stdin.isTTY) {
		throw new CliError("Pass --sql in non-interactive mode.");
	}

	note(
		`Connected to ${target.name} (${target.managedDatabase.engine}, ${readOnly ? "read-only" : "read-write"}). Type .exit or Ctrl+D to quit.`,
	);
	const rl = createInterface({
		input: process.stdin,
		output: process.stdout,
	});
	rl.setPrompt(`${target.name}${readOnly ? "" : " (rw)"}> `);
	rl.prompt();

	for await (const rawLine of rl) {
		const line = rawLine.trim();
		if (!line) {
			rl.prompt();
			continue;
		}
		if (line === ".exit" || line === "\\q" || line === "exit") {
			rl.close();
			break;
		}
		const response = await api.POST("/databases/{databaseId}/query", {
			params: { path: { databaseId: target.id } },
			body: { sql: line, readOnly, limit },
		});
		if (!response.response.ok) {
			console.error(
				styleText(
					"red",
					failureMessage(response.error, response.response.status).message,
					{ stream: process.stderr },
				),
			);
			rl.prompt();
			continue;
		}
		printQueryResult(response.data as QueryResponse);
		rl.prompt();
	}
}

export async function listDatabaseBackups(idOrName: string) {
	const { api } = await teamContext();
	const db = await resolveDatabase(api, idOrName);
	const backups = await listAllPages((cursor) =>
		send<Page<DatabaseBackup>>(
			api.GET("/databases/{databaseId}/backups", {
				params: {
					path: { databaseId: db.id },
					query: { cursor, limit: 100 },
				},
			}),
		),
	);
	if (isJson()) {
		printJson(backups);
		return;
	}
	if (backups.length === 0) {
		note(`No backups yet for ${db.name}.`);
		return;
	}
	printTable(
		["ID", "STATUS", "SIZE", "CREATED"],
		backups.map((backup) => [
			backup.id,
			backup.status,
			backup.size_bytes != null ? formatBytes(backup.size_bytes) : "-",
			backup.created_at,
		]),
	);
}

export async function createDatabaseBackup(idOrName: string) {
	const { api } = await teamContext();
	const db = await resolveDatabase(api, idOrName);
	const backup = await send<DatabaseBackup>(
		api.POST("/databases/{databaseId}/backups", {
			params: { path: { databaseId: db.id } },
		}),
	);
	if (isJson()) {
		printJson(backup);
		return;
	}
	console.log(`Created backup ${backup.id} for ${db.name}.`);
}

export async function removeDatabaseBackup(backupId: string) {
	const { api } = await teamContext();
	await confirmAction(`Delete database backup ${backupId}?`);
	await send(
		api.DELETE("/database-backups/{backupId}", {
			params: { path: { backupId } },
		}),
	);
	if (isJson()) {
		printJson({ deleted: true, id: backupId });
		return;
	}
	console.log(`Deleted backup ${backupId}.`);
}

export async function restoreDatabaseBackup(
	backupId: string,
	options: { name: string; targetTime?: string },
) {
	const { api } = await teamContext();
	const restored = await send<{ id: string; name?: string }>(
		api.POST("/database-backups/{backupId}/restore", {
			params: { path: { backupId } },
			body: {
				name: options.name,
				...(options.targetTime ? { targetTime: options.targetTime } : {}),
			},
		}),
	);
	const restoredName = restored.name ?? options.name;
	if (isJson()) {
		printJson({ ...restored, name: restoredName });
		return;
	}
	console.log(
		`Restored backup ${backupId} into ${restoredName} (${restored.id}).`,
	);
}
