import { type Api, linked, type Page, send } from "#/api";
import {
	CliError,
	confirmAction,
	isJson,
	note,
	printJson,
	printTable,
	type Size,
	SIZES,
} from "#/cli";
import { logs } from "#/commands/logs";

type CronWorkload = {
	id: string;
	name: string;
	schedule: string;
	timezone: string;
	enabled: boolean;
	size: string | { vcpu: number; memory_mb: number } | null;
	spec: {
		command: string[];
		ports: unknown[];
		restart: { policy: string };
	};
	last_run: {
		id: string;
		status: string;
		started_at: string | null;
		finished_at: string | null;
	} | null;
};

type CronRun = {
	id: string;
	workload_id: string;
	trigger: string;
	status: string;
	name: string;
	started_at: string | null;
	finished_at: string | null;
	exit_code: number | null;
};

async function listCronWorkloads(api: Api, applicationId: string) {
	return send<CronWorkload[]>(
		api.GET("/applications/{resourceId}/cron", {
			params: { path: { resourceId: applicationId } },
		}),
	);
}

async function resolveCronWorkload(
	api: Api,
	applicationId: string,
	workloadIdOrName: string,
) {
	const jobs = await listCronWorkloads(api, applicationId);
	const job = jobs.find(
		(entry) => entry.id === workloadIdOrName || entry.name === workloadIdOrName,
	);
	if (!job) {
		throw new CliError(
			`Cron job ${workloadIdOrName} was not found on this application.`,
		);
	}
	return job;
}

export async function listCron() {
	const { api, applicationId } = await linked();
	const jobs = await listCronWorkloads(api, applicationId);
	if (isJson()) {
		printJson(jobs);
		return;
	}
	if (jobs.length === 0) {
		note("No cron jobs yet. Create one with `fetan cron create`.");
		return;
	}
	printTable(
		["ID", "NAME", "SCHEDULE", "TIMEZONE", "ENABLED", "LAST RUN"],
		jobs.map((job) => [
			job.id,
			job.name,
			job.schedule,
			job.timezone,
			job.enabled ? "yes" : "no",
			job.last_run
				? `${job.last_run.status}${job.last_run.started_at ? ` (${job.last_run.started_at})` : ""}`
				: "-",
		]),
	);
}

export async function createCron(options: {
	name: string;
	schedule: string;
	command: string;
	timezone?: string;
	size?: string;
	enabled?: boolean;
}) {
	const size = (options.size ?? "micro") as Size;
	if (!SIZES.includes(size)) {
		throw new CliError(`--size must be one of: ${SIZES.join(", ")}.`);
	}
	const command = options.command.trim().split(/\s+/).filter(Boolean);
	if (command.length === 0) {
		throw new CliError("--command cannot be empty.");
	}
	const { api, applicationId } = await linked();
	const created = await send<{ id: string; name?: string }>(
		api.POST("/applications/{resourceId}/cron", {
			params: { path: { resourceId: applicationId } },
			body: {
				name: options.name,
				schedule: options.schedule,
				timezone: options.timezone ?? "UTC",
				enabled: options.enabled ?? true,
				size,
				spec: {
					command,
					ports: [],
					restart: { policy: "never" },
				},
			},
		}),
	);
	if (isJson()) {
		printJson(created);
		return;
	}
	console.log(
		`Created cron job ${created.name ?? options.name} (${created.id}).`,
	);
}

export async function enableCron(workloadIdOrName: string) {
	const { api, applicationId } = await linked();
	const job = await resolveCronWorkload(api, applicationId, workloadIdOrName);
	const result = await send<unknown>(
		api.POST("/applications/{resourceId}/cron/{workloadId}/enable", {
			params: { path: { resourceId: applicationId, workloadId: job.id } },
		}),
	);
	if (isJson()) {
		printJson(result ?? { enabled: true, id: job.id, name: job.name });
		return;
	}
	console.log(`Enabled ${job.name}.`);
}

export async function disableCron(workloadIdOrName: string) {
	const { api, applicationId } = await linked();
	const job = await resolveCronWorkload(api, applicationId, workloadIdOrName);
	const result = await send<unknown>(
		api.POST("/applications/{resourceId}/cron/{workloadId}/disable", {
			params: { path: { resourceId: applicationId, workloadId: job.id } },
		}),
	);
	if (isJson()) {
		printJson(result ?? { disabled: true, id: job.id, name: job.name });
		return;
	}
	console.log(`Disabled ${job.name}.`);
}

export async function removeCron(workloadIdOrName: string) {
	const { api, applicationId } = await linked();
	const job = await resolveCronWorkload(api, applicationId, workloadIdOrName);
	await confirmAction(`Delete cron job ${job.name} (${job.id})?`);
	await send(
		api.DELETE("/applications/{resourceId}/cron/{workloadId}", {
			params: { path: { resourceId: applicationId, workloadId: job.id } },
		}),
	);
	if (isJson()) {
		printJson({ deleted: true, id: job.id, name: job.name });
		return;
	}
	console.log(`Deleted ${job.name}.`);
}

export async function runCron(workloadIdOrName: string) {
	const { api, applicationId } = await linked();
	const job = await resolveCronWorkload(api, applicationId, workloadIdOrName);
	const run = await send<{ id?: string; runId?: string }>(
		api.POST("/applications/{resourceId}/cron/{workloadId}/run", {
			params: { path: { resourceId: applicationId, workloadId: job.id } },
			body: {},
		}),
	);
	if (isJson()) {
		printJson(run);
		return;
	}
	const runId = run?.id ?? run?.runId;
	console.log(
		runId ? `Triggered ${job.name} (run ${runId}).` : `Triggered ${job.name}.`,
	);
}

export async function listCronRuns(
	workloadIdOrName: string | undefined,
	options: { limit?: string } = {},
) {
	const limit = options.limit !== undefined ? Number(options.limit) : 20;
	if (!Number.isInteger(limit) || limit < 1) {
		throw new CliError("--limit must be a positive integer.");
	}
	const { api, applicationId } = await linked();
	const workload = workloadIdOrName
		? await resolveCronWorkload(api, applicationId, workloadIdOrName)
		: undefined;
	const page = await send<Page<CronRun>>(
		api.GET("/applications/{resourceId}/cron/runs", {
			params: {
				path: { resourceId: applicationId },
				query: {
					workloadId: workload?.id,
					limit,
				},
			},
		}),
	);
	if (isJson()) {
		printJson(page.items);
		return;
	}
	if (page.items.length === 0) {
		note("No cron runs yet.");
		return;
	}
	printTable(
		["ID", "NAME", "STATUS", "TRIGGER", "EXIT", "STARTED", "FINISHED"],
		page.items.map((run) => [
			run.id,
			run.name,
			run.status,
			run.trigger,
			run.exit_code !== null ? String(run.exit_code) : "-",
			run.started_at ?? "-",
			run.finished_at ?? "-",
		]),
	);
}

export async function cronLogs(
	runId: string,
	options: { follow?: boolean; limit?: string; timestamps?: boolean } = {},
) {
	return logs({
		source: "cron",
		jobRunId: runId,
		...options,
	});
}
