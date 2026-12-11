import { err, ok, type Result } from "neverthrow";
import createClient from "openapi-fetch";
import { z } from "zod";
import { CliError } from "./cli";
import type { paths } from "./openapi";
import { readProject, requireToken } from "./store";

// errors carry `message`, oauth device-flow errors `error` and `error_description`.
const ErrorBody = z
	.object({
		message: z.string(),
		error: z.string(),
		error_description: z.string(),
	})
	.partial();

const apiUrl = process.env.FETAN_API_URL ?? "https://api.fetan.cloud";

function failure(body: unknown, status: number) {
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
		body: JSON.stringify(init.body),
	});
	const body: unknown = await response.json().catch(() => null);
	return response.ok ? ok(body as T) : err(failure(body, response.status));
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

// the api declares no response schemas yet, so callers name the type they expect
export async function send<T>(
	request: Promise<{ data?: unknown; error?: unknown; response: Response }>,
) {
	const result = await request;
	if (!result.response.ok) {
		throw new CliError(failure(result.error, result.response.status).message);
	}
	return result.data as T;
}

// the api client for the application this directory is linked to
export async function linked() {
	const token = await requireToken();
	const project = await readProject();
	return {
		api: createApi(token, project.teamId),
		applicationId: project.applicationId,
	};
}

export function unwrap<T>(result: Result<T, { message: string }>) {
	if (result.isErr()) throw new CliError(result.error.message);
	return result.value;
}

export type Page<T> = { items: T[]; nextCursor: string | null };

export type Application = {
	id: string;
	name: string;
	region_id: string;
	application: {
		source:
			| { type: "git"; repository: string; root_dir: string; build: Build }
			| { type: "archive"; root_dir: string; build: Build }
			| { type: "image" };
	};
	primary_hostname: string | null;
	generated_hostname: string | null;
};

type Build = {
	command: string;
	builder: { type: "fetanpack" } | { type: "dockerfile"; path: string };
};
