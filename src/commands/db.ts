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
	type Size,
	SIZES,
} from "#/cli";

type Engine = "postgres" | "mysql" | "valkey" | "libsql";

type CatalogEntry = {
	label: string;
	port: number;
	default: string;
	backups: boolean;
	sql: boolean;
	versions: { id: string; image: string }[];
};

type Catalog = Record<Engine, CatalogEntry>;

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
		version: string;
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
		version: string;
		username: string | null;
		database_name: string | null;
		public: boolean;
		backup_hour: number | null;
		backup_retention_days: number | null;
		pitr: boolean;
		deletion_protection?: boolean;
		settings?: Record<string, unknown>;
	};
	environments?: {
		workloads?: {
			size: string | null;
			vcpu: number;
			memory_mb: number;
		}[];
	}[];
	volumes?: {
		size_mb: number;
		max_size_mb?: number | null;
		status?: string;
	}[];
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

type CommandResponse = {
	output: unknown;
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

function printCommandOutput(response: CommandResponse) {
	const { output } = response;
	if (output === null || output === undefined) {
		console.log("(nil)");
		return;
	}
	if (Array.isArray(output)) {
		if (output.length === 0) {
			console.log("(empty array)");
			return;
		}
		output.forEach((item, index) => {
			const formatted =
				typeof item === "object" && item !== null
					? JSON.stringify(item)
					: String(item);
			console.log(`${index + 1}) ${formatted}`);
		});
		return;
	}
	if (typeof output === "object") {
		printJson(output);
		return;
	}
	console.log(String(output));
}

function tokenizeArgs(input: string) {
	return Array.from(input.matchAll(/"((?:[^"\\]|\\.)*)"|'([^']*)'|(\S+)/g)).map(
		(match) => {
			if (match[1] !== undefined) {
				return match[1].replace(/\\(.)/g, "$1");
			}
			if (match[2] !== undefined) return match[2];
			return match[3] ?? "";
		},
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
		["ID", "NAME", "ENGINE", "VERSION", "REGION", "STATUS"],
		items.map((db) => [
			db.id,
			db.name,
			db.managedDatabase.engine,
			db.managedDatabase.version,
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
	const workload = db.environments?.[0]?.workloads?.[0];
	const volume = db.volumes?.[0];
	const settingsEntries = Object.entries(db.managedDatabase.settings ?? {});
	printTable(
		["FIELD", "VALUE"],
		[
			["id", db.id],
			["name", db.name],
			["status", db.status],
			["engine", db.managedDatabase.engine],
			["version", db.managedDatabase.version],
			["region", `${db.region.name} (${db.region.code})`],
			[
				"size",
				workload
					? `${workload.size ?? "custom"} (${workload.vcpu} vCPU, ${workload.memory_mb} MB)`
					: "-",
			],
			["storage", volume ? `${volume.size_mb} MB` : "-"],
			["host", db.host ?? "-"],
			["port", db.port !== null ? String(db.port) : "-"],
			["database", db.managedDatabase.database_name ?? "-"],
			["username", db.managedDatabase.username ?? "-"],
			["public", db.managedDatabase.public ? "yes" : "no"],
			[
				"deletion protection",
				db.managedDatabase.deletion_protection ? "enabled" : "disabled",
			],
			[
				"backups",
				db.managedDatabase.backup_retention_days
					? `${db.managedDatabase.backup_retention_days}d @ ${db.managedDatabase.backup_hour ?? 0}:00 UTC`
					: "disabled",
			],
			["pitr", db.managedDatabase.pitr ? "enabled" : "disabled"],
			...(settingsEntries.length > 0
				? [
						[
							"settings",
							settingsEntries.map(([k, v]) => `${k}=${String(v)}`).join(", "),
						],
					]
				: []),
			...(db.failureReason ? [["failure", db.failureReason]] : []),
		],
	);
}

export async function resizeDatabase(
	idOrName: string,
	options: {
		name?: string;
		size?: string;
		storageMb?: string;
		public?: boolean;
		private?: boolean;
		pitr?: boolean;
		deletionProtection?: boolean;
		pooling?: boolean;
		persistence?: string;
		maxmemoryPolicy?: string;
		innodbBufferPoolSizeMb?: string;
		maxConnections?: string;
		performanceSchema?: boolean;
	},
) {
	const { api } = await teamContext();
	const target = await resolveDatabase(api, idOrName);
	if (options.size && !SIZES.includes(options.size as Size)) {
		throw new CliError(`--size must be one of: ${SIZES.join(", ")}.`);
	}
	const storageMb =
		options.storageMb !== undefined
			? parsePositiveInt(options.storageMb, "--storage-mb")
			: undefined;
	const settings: Record<string, unknown> = {};
	if (options.pooling !== undefined) settings.pooling = options.pooling;
	if (options.persistence !== undefined)
		settings.persistence = options.persistence;
	if (options.maxmemoryPolicy !== undefined)
		settings.maxmemory_policy = options.maxmemoryPolicy;
	if (options.innodbBufferPoolSizeMb !== undefined) {
		settings.innodb_buffer_pool_size_mb = parsePositiveInt(
			options.innodbBufferPoolSizeMb,
			"--innodb-buffer-pool-size-mb",
		);
	}
	if (options.maxConnections !== undefined) {
		settings.max_connections = parsePositiveInt(
			options.maxConnections,
			"--max-connections",
		);
	}
	if (options.performanceSchema !== undefined) {
		settings.performance_schema = options.performanceSchema;
	}

	const body: Record<string, unknown> = {
		...(options.name ? { name: options.name } : {}),
		...(options.size ? { size: options.size } : {}),
		...(storageMb !== undefined ? { storageMb } : {}),
		...(options.public ? { public: true } : {}),
		...(options.private ? { public: false } : {}),
		...(options.pitr !== undefined ? { pitr: options.pitr } : {}),
		...(options.deletionProtection !== undefined
			? { deletionProtection: options.deletionProtection }
			: {}),
		...(Object.keys(settings).length > 0 ? { settings } : {}),
	};
	if (Object.keys(body).length === 0) {
		throw new CliError(
			"Pass at least one option to update (for example --size or --storage-mb).",
		);
	}

	const updated = await send<{ id: string; name: string }>(
		api.PATCH("/databases/{databaseId}", {
			params: { path: { databaseId: target.id } },
			body: body as never,
		}),
	);
	if (isJson()) {
		printJson(updated);
		return;
	}
	console.log(`Updated ${updated.name ?? target.name} (${updated.id}).`);
}

type DatabaseMetricsResponse = {
	cpu: [string, number][];
	memory: [string, number][];
	disk_used: [string, number][];
	disk_capacity: [string, number][];
};

const METRIC_RANGES: Record<string, { seconds: number; step: number }> = {
	"1h": { seconds: 3600, step: 60 },
	"24h": { seconds: 86_400, step: 720 },
	"7d": { seconds: 7 * 86_400, step: 5040 },
	"30d": { seconds: 30 * 86_400, step: 21_600 },
};

export async function databaseMetrics(
	idOrName: string,
	options: { range?: string } = {},
) {
	const rangeKey = options.range ?? "24h";
	const spec = METRIC_RANGES[rangeKey];
	if (!spec) {
		throw new CliError("--range must be one of: 1h, 24h, 7d, 30d.");
	}
	const { api } = await teamContext();
	const target = await resolveDatabase(api, idOrName);
	const until = new Date();
	const since = new Date(until.getTime() - spec.seconds * 1000);
	const metrics = await send<DatabaseMetricsResponse>(
		(api.GET as unknown as (path: string, init: unknown) => Promise<unknown>)(
			"/databases/{databaseId}/metrics",
			{
				params: {
					path: { databaseId: target.id },
					query: {
						since: since.toISOString(),
						until: until.toISOString(),
						step: spec.step,
					},
				},
			},
		) as never,
	);
	if (isJson()) {
		printJson(metrics);
		return;
	}
	const latest = (points: [string, number][]) => points.at(-1)?.[1];
	const peak = (points: [string, number][]) =>
		points.length > 0
			? points.reduce((max, [, value]) => Math.max(max, value), 0)
			: undefined;
	const cpuNow = latest(metrics.cpu);
	const cpuMax = peak(metrics.cpu);
	const memNow = latest(metrics.memory);
	const memMax = peak(metrics.memory);
	const diskUsed = latest(metrics.disk_used);
	const diskPeak = peak(metrics.disk_used);
	const diskCap = latest(metrics.disk_capacity);
	printTable(
		["METRIC", "LATEST", "PEAK"],
		[
			[
				"CPU",
				cpuNow !== undefined ? `${cpuNow.toFixed(1)}%` : "-",
				cpuMax !== undefined ? `${cpuMax.toFixed(1)}%` : "-",
			],
			[
				"Memory",
				memNow !== undefined ? `${memNow.toFixed(1)}%` : "-",
				memMax !== undefined ? `${memMax.toFixed(1)}%` : "-",
			],
			[
				"Disk",
				diskUsed !== undefined && diskCap !== undefined
					? `${formatBytes(diskUsed)} / ${formatBytes(diskCap)}`
					: diskUsed !== undefined
						? formatBytes(diskUsed)
						: "-",
				diskPeak !== undefined ? formatBytes(diskPeak) : "-",
			],
		],
	);
}

export async function createDatabase(options: {
	name?: string;
	engine?: string;
	version?: string;
	region?: string;
	size?: string;
	storageMb?: string;
}) {
	const { api } = await teamContext();
	const [catalog, regions] = await Promise.all([
		send<Catalog>(api.GET("/databases/catalog")),
		send<Region[]>(api.GET("/regions")),
	]);

	const name = options.name ?? (await promptText("Database name"));

	const engines = Object.entries(catalog).map(([id, entry]) => ({
		id: id as Engine,
		...entry,
	}));
	const selectedEngine = options.engine
		? engines.find((entry) => entry.id === options.engine)
		: await pick({
				message: "Choose an engine",
				empty: "No database engines available.",
				nonInteractiveHint:
					"Multiple engines available. Pass --engine <engine>.",
				items: engines,
				label: (entry) => entry.label,
			});
	if (!selectedEngine) {
		throw new CliError(
			`--engine must be one of: ${engines.map((entry) => entry.id).join(", ")}.`,
		);
	}

	const version = options.version ?? selectedEngine.default;
	if (!selectedEngine.versions.some((entry) => entry.id === version)) {
		throw new CliError(
			`Version ${version} is not available for ${selectedEngine.id}.`,
		);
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

	const size = (options.size ?? "micro") as Size;
	if (!SIZES.includes(size)) {
		throw new CliError(`--size must be one of: ${SIZES.join(", ")}.`);
	}
	const storageMb =
		options.storageMb !== undefined
			? parsePositiveInt(options.storageMb, "--storage-mb")
			: 1024;

	const created = await send<{ id: string; name?: string }>(
		api.POST("/databases", {
			body: {
				name,
				engine: selectedEngine.id,
				version,
				regionId: region.id,
				size,
				storageMb,
			},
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
	options: { sql?: string; cmd?: string[]; write?: boolean; limit?: string },
) {
	if (options.sql !== undefined && options.cmd !== undefined) {
		throw new CliError("Pass either --sql or --cmd, not both.");
	}
	const limit =
		options.limit !== undefined
			? parsePositiveInt(options.limit, "--limit")
			: 100;
	const readOnly = !options.write;

	const { api } = await teamContext();
	const target = await resolveDatabase(api, idOrName);
	const catalog = await send<Catalog>(api.GET("/databases/catalog"));
	const isSql = catalog[target.managedDatabase.engine]?.sql ?? true;

	if (options.sql !== undefined) {
		if (!isSql) {
			throw new CliError(
				`${target.name} (${target.managedDatabase.engine}) does not support SQL queries. Use --cmd instead.`,
			);
		}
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

	if (options.cmd !== undefined) {
		if (isSql) {
			throw new CliError(
				`${target.name} (${target.managedDatabase.engine}) is a SQL database. Use --sql instead.`,
			);
		}
		const response = await send<CommandResponse>(
			api.POST("/databases/{databaseId}/command", {
				params: { path: { databaseId: target.id } },
				body: { args: options.cmd, readOnly },
			}),
		);
		if (isJson()) {
			printJson(response);
			return;
		}
		printCommandOutput(response);
		return;
	}

	if (!process.stdin.isTTY) {
		throw new CliError(
			`Pass ${isSql ? "--sql" : "--cmd"} in non-interactive mode.`,
		);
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
		if (isSql) {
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
			continue;
		}
		const args = tokenizeArgs(line);
		if (args.length === 0) {
			rl.prompt();
			continue;
		}
		const response = await api.POST("/databases/{databaseId}/command", {
			params: { path: { databaseId: target.id } },
			body: { args, readOnly },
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
		printCommandOutput(response.data as CommandResponse);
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
