import { err, ok, type Result } from "neverthrow";
import createClient from "openapi-fetch";
import { z } from "zod";
import { CliError, getGlobalOptions, pick } from "./cli";
import type { paths } from "./openapi";
import { readOptionalProject, readProject, requireToken } from "./store";

// errors carry `message`, oauth device-flow errors `error` and `error_description`.
const ErrorBody = z
	.object({
		message: z.string(),
		error: z.string(),
		error_description: z.string(),
	})
	.partial();

export const apiUrl = "https://api.fetan.cloud";

export function failureMessage(body: unknown, status: number) {
	const parsed = ErrorBody.safeParse(body).data;
	return {
		message:
			parsed?.message ??
			parsed?.error_description ??
			`Request failed with status ${status}.`,
		code: parsed?.error,
	};
}

export async function accounts<T>(
	path: string,
	init: { token?: string; body?: unknown } = {},
) {
	const response = await fetch(`${apiUrl}/v1/accounts${path}`, {
		method: init.body === undefined ? "GET" : "POST",
		headers: {
			"content-type": "application/json",
			...(init.token && { authorization: `Bearer ${init.token}` }),
		},
		body: init.body === undefined ? undefined : JSON.stringify(init.body),
	});
	const body: unknown = await response.json().catch(() => null);
	return response.ok
		? ok(body as T)
		: err(failureMessage(body, response.status));
}

export function createApi(token: string, teamId?: string) {
	const client = createClient<paths>({ baseUrl: `${apiUrl}/v1` });
	client.use({
		onRequest({ request }) {
			request.headers.set("authorization", `Bearer ${token}`);
			if (teamId) request.headers.set("fetan-team", teamId);
		},
	});
	return client;
}

export type Api = ReturnType<typeof createApi>;

// the api declares no response schemas yet, so callers name the type they expect.
export async function send<T>(
	request: Promise<{ data?: unknown; error?: unknown; response: Response }>,
) {
	const result = await request;
	if (!result.response.ok) {
		throw new CliError(
			failureMessage(result.error, result.response.status).message,
		);
	}
	return result.data as T;
}

export type Organization = {
	id: string;
	name: string;
	handle: string;
	teams: { id: string; name: string; handle: string }[];
};

export async function pickTeam(token: string) {
	const organizations = await send<Organization[]>(
		createApi(token).GET("/organizations"),
	);
	return pick({
		message: "Choose a team",
		empty: "You aren't in a team yet.",
		nonInteractiveHint:
			"Multiple teams found. Pass --team <id> or set FETAN_TEAM_ID.",
		items: organizations.flatMap((organization) =>
			organization.teams.map((team) => ({
				...team,
				label: `${organization.name} / ${team.name}`,
			})),
		),
		label: (team) => team.label,
	});
}

// resolves a team context from --team, FETAN_TEAM_ID, linked project, or picker.
export async function teamContext(explicitTeamId?: string) {
	const token = await requireToken();
	const options = getGlobalOptions();
	const resolvedTeamId =
		explicitTeamId ??
		options.team ??
		process.env.FETAN_TEAM_ID ??
		(await readOptionalProject())?.teamId ??
		(await pickTeam(token)).id;
	return {
		api: createApi(token, resolvedTeamId),
		token,
		teamId: resolvedTeamId,
	};
}

// resolves the api client and applicationId from flags, env vars, or .fetan/project.json.
export async function linked(explicitAppId?: string) {
	const token = await requireToken();
	const options = getGlobalOptions();
	const appOverride = explicitAppId ?? options.app ?? process.env.FETAN_APP_ID;
	const teamOverride = options.team ?? process.env.FETAN_TEAM_ID;
	if (appOverride) {
		const teamId =
			teamOverride ??
			(await readOptionalProject())?.teamId ??
			(await pickTeam(token)).id;
		return {
			api: createApi(token, teamId),
			token,
			teamId,
			applicationId: appOverride,
		};
	}
	const project = await readProject();
	const teamId = teamOverride ?? project.teamId;
	return {
		api: createApi(token, teamId),
		token,
		teamId,
		applicationId: project.applicationId,
	};
}

// resolves an application from an explicit id/name, --app, FETAN_APP_ID, linked project, or picker.
export async function resolveApp(explicitApp?: string) {
	const options = getGlobalOptions();
	const target = explicitApp ?? options.app ?? process.env.FETAN_APP_ID;
	if (!target) {
		const project = await readOptionalProject();
		if (project) {
			const token = await requireToken();
			const teamId =
				options.team ?? process.env.FETAN_TEAM_ID ?? project.teamId;
			return {
				api: createApi(token, teamId),
				token,
				teamId,
				applicationId: project.applicationId,
			};
		}
	}
	const { api, token, teamId } = await teamContext();
	if (target) {
		if (target.startsWith("app_")) {
			return { api, token, teamId, applicationId: target };
		}
		const apps = await listAllPages<{ id: string; name: string }>((cursor) =>
			send<Page<{ id: string; name: string }>>(
				api.GET("/applications", { params: { query: { cursor, limit: 100 } } }),
			),
		);
		const match = apps.find(
			(entry) => entry.id === target || entry.name === target,
		);
		if (!match) throw new CliError(`Application ${target} was not found.`);
		return { api, token, teamId, applicationId: match.id };
	}
	const apps = await listAllPages<{ id: string; name: string }>((cursor) =>
		send<Page<{ id: string; name: string }>>(
			api.GET("/applications", { params: { query: { cursor, limit: 100 } } }),
		),
	);
	const picked = await pick({
		message: "Choose an application",
		empty: "No applications in this team yet.",
		nonInteractiveHint:
			"No linked project. Pass an app name/id, --app <id>, or run `fetan link`.",
		items: apps,
		label: (entry) => `${entry.name} (${entry.id})`,
	});
	return { api, token, teamId, applicationId: picked.id };
}

export async function listAllPages<T>(
	fetchPage: (cursor?: string) => Promise<Page<T>>,
	cursor?: string,
): Promise<T[]> {
	const page = await fetchPage(cursor);
	if (!page.nextCursor) return page.items;
	return [...page.items, ...(await listAllPages(fetchPage, page.nextCursor))];
}

export function unwrap<T>(result: Result<T, { message: string }>) {
	if (result.isErr()) throw new CliError(result.error.message);
	return result.value;
}

export type Deployment = {
	id: string;
	status:
		| "queued"
		| "building"
		| "deploying"
		| "live"
		| "failed"
		| "canceled"
		| "superseded";
	error: string | null;
	build: { id: string } | null;
};

export type Page<T> = { items: T[]; nextCursor: string | null };

export type Build = {
	command: string;
	builder: { type: "fetanpack" } | { type: "dockerfile"; path: string };
};

export type ApplicationSource =
	| {
			type: "git";
			provider: "github" | "gitlab";
			installation_id: string;
			repository: string;
			branch: string;
			root_dir: string;
			auto_deploy: boolean;
			watch_paths: string[];
			build: Build;
	  }
	| {
			type: "archive";
			object: string;
			filename: string;
			root_dir: string;
			build: Build;
	  }
	| {
			type: "image";
			image: string;
			tag: string;
			credential_id?: string;
	  };

export type Application = {
	id: string;
	name: string;
	status: string;
	region_id: string;
	application: {
		type: "service" | "worker";
		source: ApplicationSource;
	};
	workloads: {
		id: string;
		name: string;
		lifecycle: string;
		size: string | null;
		vcpu: number;
		memory_mb: number;
		min_replicas: number;
		max_replicas: number;
		scale: unknown[];
	}[];
	deployment: {
		id: string;
		status: string;
		created_at: string;
	} | null;
	live_deployment_id: string | null;
	primary_hostname: string | null;
	generated_hostname: string | null;
	created_at: string;
};
