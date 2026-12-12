import {
	type Api,
	type Application,
	type Deployment,
	resolveApp,
	send,
} from "#/api";
import { CliError, isJson, note, printJson } from "#/cli";
import { streamSse } from "#/sse";

export type LogEntry = {
	timestamp: string;
	line: string;
	stream?: "stdout" | "stderr";
	instance?: string;
	level?: string;
};

type LogPage = {
	entries: LogEntry[];
	nextCursor: string | null;
};

export type LogOptions = {
	source?: "runtime" | "build" | "cron";
	build?: boolean;
	buildId?: string;
	deploymentId?: string;
	jobRunId?: string;
	instance?: string;
	stream?: "stdout" | "stderr";
	level?: "debug" | "info" | "warn" | "error";
	limit?: string;
	since?: string;
	until?: string;
	search?: string;
	timestamps?: boolean;
	follow?: boolean;
};

const units = { s: 1000, m: 60_000, h: 3_600_000, d: 86_400_000 };

function parseTime(value: string, flag: string) {
	const match = /^(\d+)([smhd])$/.exec(value);
	const date = match
		? new Date(
				Date.now() - Number(match[1]) * units[match[2] as keyof typeof units],
			)
		: new Date(value);
	if (Number.isNaN(date.getTime())) {
		throw new CliError(`${flag} takes 30m, 2h or an ISO time, not ${value}.`);
	}
	return date.toISOString();
}

export function formatLogLine(entry: LogEntry, timestamps?: boolean) {
	return timestamps ? `${entry.timestamp}  ${entry.line}` : entry.line;
}

// prints every line after the cursor and returns the cursor to continue from.
export async function drain(
	api: Api,
	id: string,
	cursor: string | undefined,
	build?: { source: "build"; buildId: string },
): Promise<string | undefined> {
	const page = await send<LogPage>(
		api.GET("/applications/{id}/logs", {
			params: {
				path: { id },
				query: { ...build, order: "forward", limit: 1000, cursor },
			},
		}),
	);
	page.entries.forEach((entry) => console.log(entry.line));
	return page.nextCursor
		? drain(api, id, page.nextCursor, build)
		: (page.entries.at(-1)?.timestamp ?? cursor);
}

export async function logs(
	appOrOptions?: string | LogOptions,
	maybeOptions?: LogOptions,
) {
	const appArg = typeof appOrOptions === "string" ? appOrOptions : undefined;
	const options =
		typeof appOrOptions === "object" && appOrOptions !== null
			? appOrOptions
			: (maybeOptions ?? {});
	const limit = options.limit ? Number(options.limit) : 200;
	if (!Number.isInteger(limit) || limit < 1 || limit > 1000) {
		throw new CliError("--limit must be an integer between 1 and 1000.");
	}
	const since = options.since && parseTime(options.since, "--since");
	const until = options.until && parseTime(options.until, "--until");
	const { api, token, teamId, applicationId } = await resolveApp(appArg);
	let buildId = options.buildId;
	let source =
		options.source ?? (buildId || options.build ? "build" : undefined);
	if ((options.build || source === "build") && !buildId) {
		const app = await send<Application>(
			api.GET("/applications/{id}", {
				params: { path: { id: applicationId } },
			}),
		);
		const latestDeploymentId = app.deployment?.id ?? app.live_deployment_id;
		if (!latestDeploymentId) {
			throw new CliError("This application has no deployments yet.");
		}
		const deployment = await send<Deployment>(
			api.GET("/deployments/{deploymentId}", {
				params: { path: { deploymentId: latestDeploymentId } },
			}),
		);
		if (!deployment.build?.id) {
			throw new CliError(
				`Deployment ${latestDeploymentId} has no build logs (image deploy).`,
			);
		}
		buildId = deployment.build.id;
		source = "build";
	}
	const recent = await send<LogPage>(
		api.GET("/applications/{id}/logs", {
			params: {
				path: { id: applicationId },
				query: {
					order: "backward",
					limit,
					source,
					buildId,
					deploymentId: options.deploymentId,
					jobRunId: options.jobRunId,
					instance: options.instance,
					stream: options.stream,
					level: options.level,
					since,
					until,
					search: options.search,
				},
			},
		}),
	);
	const entries = recent.entries.reverse();
	if (isJson() && !options.follow) {
		printJson(entries);
		return;
	}
	if (entries.length === 0 && !options.follow) {
		note(
			source === "build"
				? "No build logs found."
				: "No logs found. For build output, run `fetan logs --build`.",
		);
		return;
	}
	entries.forEach((entry) =>
		console.log(
			isJson()
				? JSON.stringify(entry)
				: formatLogLine(entry, options.timestamps),
		),
	);
	if (!options.follow) return;

	const tailSince = entries.at(-1)?.timestamp ?? since;
	for await (const entry of streamSse<LogEntry>(
		`/applications/${applicationId}/logs/tail`,
		{
			token,
			teamId,
			query: {
				source,
				buildId,
				deploymentId: options.deploymentId,
				jobRunId: options.jobRunId,
				instance: options.instance,
				stream: options.stream,
				level: options.level,
				since: tailSince,
				search: options.search,
			},
		},
	)) {
		console.log(
			isJson()
				? JSON.stringify(entry)
				: formatLogLine(entry, options.timestamps),
		);
	}
}
