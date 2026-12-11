import { type Api, listAllPages, type Page, send, teamContext } from "#/api";
import {
	CliError,
	confirmAction,
	isJson,
	note,
	printJson,
	printTable,
} from "#/cli";
import { streamSse } from "#/sse";

type PulseApp = {
	id: string;
	name: string;
	key: string;
	status: "active" | "disabled";
	client_events: boolean;
	user_auth_required: boolean;
	allowed_origins: string[];
	created_at: string;
};

type CreatedPulseApp = {
	id: string;
	name: string;
	key: string;
	secret: string;
	created_at: string;
};

type PulseEvent =
	| { type: "channel_occupied"; appId: string; channel: string }
	| { type: "channel_vacated"; appId: string; channel: string }
	| { type: "member_added"; appId: string; channel: string; userId: string }
	| { type: "member_removed"; appId: string; channel: string; userId: string }
	| {
			type: "client_event" | "api_message";
			appId: string;
			channel: string;
			event: string;
			data: string;
			socketId?: string;
			userId?: string;
	  }
	| { type: "connection_opened"; appId: string; socketId: string }
	| { type: "connection_closed"; appId: string; socketId: string };

const PULSE_STATUSES = ["active", "disabled"] as const;

function parsePulseStatus(status?: string) {
	if (status === undefined) return undefined;
	const match = PULSE_STATUSES.find((entry) => entry === status);
	if (!match) {
		throw new CliError(
			`--status must be one of: ${PULSE_STATUSES.join(", ")}.`,
		);
	}
	return match;
}

async function listAllPulseApps(
	api: Api,
	query?: { search?: string; status?: "active" | "disabled" },
) {
	return listAllPages((cursor) =>
		send<Page<PulseApp>>(
			api.GET("/pulse/apps", {
				params: {
					query: {
						cursor,
						limit: 100,
						search: query?.search,
						status: query?.status,
					},
				},
			}),
		),
	);
}

async function resolvePulseApp(api: Api, idOrName: string) {
	const apps = await listAllPulseApps(api);
	const found =
		apps.find((entry) => entry.id === idOrName) ??
		apps.find((entry) => entry.name === idOrName);
	if (!found) throw new CliError(`Pulse app ${idOrName} was not found.`);
	return found;
}

function formatPulseEvent(event: PulseEvent) {
	if ("event" in event) {
		return `[${event.channel}] ${event.event}: ${event.data}`;
	}
	if ("channel" in event && "userId" in event) {
		return `[${event.channel}] ${event.type}: ${event.userId}`;
	}
	if ("channel" in event) {
		return `[${event.channel}] ${event.type}`;
	}
	return `${event.type}: ${event.socketId}`;
}

export async function listPulseApps(options: {
	search?: string;
	status?: string;
}) {
	const status = parsePulseStatus(options.status);
	const { api } = await teamContext();
	const items = await listAllPulseApps(api, {
		search: options.search,
		status,
	});
	if (isJson()) {
		printJson(items);
		return;
	}
	if (items.length === 0) {
		note("No Pulse apps yet. Create one with `fetan pulse create <name>`.");
		return;
	}
	printTable(
		["ID", "NAME", "KEY", "STATUS", "CLIENT EVENTS", "USER AUTH", "CREATED"],
		items.map((app) => [
			app.id,
			app.name,
			app.key,
			app.status,
			app.client_events ? "yes" : "no",
			app.user_auth_required ? "yes" : "no",
			app.created_at,
		]),
	);
}

export async function getPulseApp(idOrName: string) {
	const { api } = await teamContext();
	const resolved = await resolvePulseApp(api, idOrName);
	const app = await send<PulseApp>(
		api.GET("/pulse/apps/{id}", {
			params: { path: { id: resolved.id } },
		}),
	);
	if (isJson()) {
		printJson(app);
		return;
	}
	printTable(
		["FIELD", "VALUE"],
		[
			["id", app.id],
			["name", app.name],
			["key", app.key],
			["status", app.status],
			["client_events", app.client_events ? "yes" : "no"],
			["user_auth_required", app.user_auth_required ? "yes" : "no"],
			[
				"allowed_origins",
				app.allowed_origins.length > 0 ? app.allowed_origins.join(", ") : "*",
			],
			["created_at", app.created_at],
		],
	);
}

export async function createPulseApp(
	name: string,
	options: { clientEvents?: boolean; userAuth?: boolean; origin?: string[] },
) {
	const { api } = await teamContext();
	const created = await send<CreatedPulseApp>(
		api.POST("/pulse/apps", {
			body: {
				name,
				...(options.clientEvents !== undefined
					? { clientEvents: options.clientEvents }
					: {}),
				...(options.userAuth !== undefined
					? { userAuthRequired: options.userAuth }
					: {}),
				...(options.origin !== undefined
					? { allowedOrigins: options.origin }
					: {}),
			},
		}),
	);
	if (isJson()) {
		printJson(created);
		return;
	}
	console.log(`Created Pulse app ${created.name} (${created.id}).`);
	console.log(`Key: ${created.key}`);
	console.log(`Secret: ${created.secret}`);
	note("Save this secret now or reveal it later with `fetan pulse secret`.");
}

export async function removePulseApp(idOrName: string) {
	const { api } = await teamContext();
	const app = await resolvePulseApp(api, idOrName);
	await confirmAction(`Delete Pulse app ${app.name} (${app.id})?`);
	await send(
		api.DELETE("/pulse/apps/{id}", {
			params: { path: { id: app.id } },
		}),
	);
	if (isJson()) {
		printJson({ deleted: true, id: app.id, name: app.name });
		return;
	}
	console.log(`Deleted ${app.name}.`);
}

export async function revealPulseSecret(idOrName: string) {
	const { api } = await teamContext();
	const app = await resolvePulseApp(api, idOrName);
	const result = await send<{ id: string; secret: string }>(
		api.GET("/pulse/apps/{id}/secret", {
			params: { path: { id: app.id } },
		}),
	);
	if (isJson()) {
		printJson(result);
		return;
	}
	console.log(result.secret);
}

export async function rotatePulseKey(
	idOrName: string,
	options: { graceHours?: string },
) {
	const graceHours =
		options.graceHours === undefined ? undefined : Number(options.graceHours);
	if (
		graceHours !== undefined &&
		(!Number.isInteger(graceHours) || graceHours < 1 || graceHours > 720)
	) {
		throw new CliError("--grace-hours must be an integer between 1 and 720.");
	}
	const { api } = await teamContext();
	const app = await resolvePulseApp(api, idOrName);
	await confirmAction(`Rotate secret for Pulse app ${app.name} (${app.id})?`);
	const result = await send<{ secret: string }>(
		api.POST("/pulse/apps/{id}/keys/rotate", {
			params: { path: { id: app.id } },
			body: graceHours !== undefined ? { graceHours } : {},
		}),
	);
	if (isJson()) {
		printJson({ id: app.id, ...result });
		return;
	}
	console.log(`Rotated secret for ${app.name}.`);
	console.log(`Secret: ${result.secret}`);
}

export async function sendPulseEvent(
	idOrName: string,
	options: {
		channel: string;
		event: string;
		data: string;
		socketId?: string;
	},
) {
	const { api } = await teamContext();
	const app = await resolvePulseApp(api, idOrName);
	const result = await send<unknown>(
		api.POST("/pulse/apps/{id}/events", {
			params: { path: { id: app.id } },
			body: {
				channel: options.channel,
				event: options.event,
				data: options.data,
				...(options.socketId !== undefined
					? { socketId: options.socketId }
					: {}),
			},
		}),
	);
	if (isJson()) {
		printJson(
			result ?? {
				sent: true,
				id: app.id,
				channel: options.channel,
				event: options.event,
			},
		);
		return;
	}
	console.log(`Sent ${options.event} to ${options.channel}.`);
}

export async function debugPulseApp(idOrName: string) {
	const { api, token, teamId } = await teamContext();
	const app = await resolvePulseApp(api, idOrName);
	note(`Streaming debug events for ${app.name} (${app.id})...`);
	for await (const event of streamSse<PulseEvent>(
		`/pulse/apps/${app.id}/debug`,
		{ token, teamId },
	)) {
		console.log(isJson() ? JSON.stringify(event) : formatPulseEvent(event));
	}
}
