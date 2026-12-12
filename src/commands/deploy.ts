import { scheduler } from "node:timers/promises";
import {
	type Api,
	type Application,
	type Deployment,
	linked,
	send,
} from "#/api";
import { CliError, isJson, note, printJson } from "#/cli";
import { uploadSourceArchive } from "#/commands/apps";
import { formatLogLine, type LogEntry } from "#/commands/logs";
import { streamSse } from "#/sse";

export type DeployOptions = {
	dir?: string;
	detach?: boolean;
	wait?: boolean;
	commit?: string;
	branch?: string;
	image?: string;
	cache?: boolean;
};

async function streamBuildLogs(options: {
	token: string;
	teamId: string;
	applicationId: string;
	buildId: string;
	signal: AbortSignal;
}) {
	try {
		for await (const entry of streamSse<LogEntry>(
			`/applications/${options.applicationId}/logs/tail`,
			{
				token: options.token,
				teamId: options.teamId,
				query: { source: "build", buildId: options.buildId },
				signal: options.signal,
			},
		)) {
			if (!isJson()) console.log(formatLogLine(entry));
		}
	} catch (error) {
		if (!options.signal.aborted && error instanceof CliError) {
			note(error.message);
		}
	}
}

async function watchDeploymentState(options: {
	api: Api;
	token: string;
	teamId: string;
	applicationId: string;
	deploymentId: string;
}) {
	const logAbort = new AbortController();
	let tailPromise: Promise<void> | null = null;
	let watchedBuildId: string | null = null;

	const checkStatus = async () => {
		const deployment = await send<Deployment>(
			options.api.GET("/deployments/{deploymentId}", {
				params: { path: { deploymentId: options.deploymentId } },
			}),
		);
		if (deployment.build && watchedBuildId !== deployment.build.id) {
			watchedBuildId = deployment.build.id;
			tailPromise = streamBuildLogs({
				token: options.token,
				teamId: options.teamId,
				applicationId: options.applicationId,
				buildId: deployment.build.id,
				signal: logAbort.signal,
			});
		}
		return deployment;
	};

	try {
		for (;;) {
			const deployment = await checkStatus();
			if (deployment.status === "live") return deployment;
			if (["failed", "canceled", "superseded"].includes(deployment.status)) {
				throw new CliError(
					deployment.error ?? `Deployment ${deployment.status}.`,
				);
			}
			await scheduler.wait(2500);
		}
	} finally {
		logAbort.abort();
		await tailPromise;
	}
}

async function waitForReadyInstance(api: Api, application: Application) {
	if (
		application.workloads.length > 0 &&
		application.workloads.every((workload) => workload.min_replicas === 0)
	) {
		note("Deployment is live (scales to zero when idle).");
		return;
	}
	note("Waiting for instance to be ready...");
	const deadline = Date.now() + 120_000;
	for (;;) {
		const instances = await send<{ status: string }[]>(
			api.GET("/applications/{id}/instances", {
				params: { path: { id: application.id } },
			}),
		);
		if (instances.some((instance) => instance.status === "running")) {
			return;
		}
		if (Date.now() >= deadline) {
			throw new CliError(
				"Timed out waiting for a running instance. Check `fetan logs` and `fetan apps status`.",
			);
		}
		await scheduler.wait(2000);
	}
}

export async function deploy(options: DeployOptions = {}) {
	const { api, token, teamId, applicationId } = await linked();
	const application = await send<Application>(
		api.GET("/applications/{id}", { params: { path: { id: applicationId } } }),
	);
	const source = application.application.source;

	const deploymentId = await (async () => {
		if (source.type === "archive") {
			const object = await uploadSourceArchive(
				api,
				application.region_id,
				options.dir ?? process.cwd(),
			);
			const updated = await send<{ deploymentId: string }>(
				api.PATCH("/applications/{id}", {
					params: { path: { id: applicationId } },
					body: {
						source: {
							type: "archive",
							object,
							filename: "source.zip",
							root_dir: source.root_dir,
							build: source.build,
						},
						deploy: true,
					},
				}),
			);
			return updated.deploymentId;
		}
		if (source.type === "git") {
			const created = await send<{ id: string }>(
				api.POST("/applications/{resourceId}/deployments", {
					params: { path: { resourceId: applicationId } },
					body: {
						commitSha: options.commit,
						commitBranch: options.branch,
						useCache: options.cache ?? true,
					},
				}),
			);
			return created.id;
		}
		const created = await send<{ id: string }>(
			api.POST("/applications/{resourceId}/deployments", {
				params: { path: { resourceId: applicationId } },
				body: { image: options.image },
			}),
		);
		return created.id;
	})();

	if (options.detach) {
		if (isJson()) {
			printJson({ deploymentId, applicationId });
			return;
		}
		console.log(deploymentId);
		return;
	}

	note(`Deploying ${application.name} (${deploymentId})`);
	const deployment = await watchDeploymentState({
		api,
		token,
		teamId,
		applicationId,
		deploymentId,
	});
	if (options.wait) {
		await waitForReadyInstance(api, application);
	}
	const hostname =
		application.primary_hostname ?? application.generated_hostname;
	if (isJson()) {
		printJson({
			deployment,
			url: hostname ? `https://${hostname}` : null,
		});
		return;
	}
	console.log(
		hostname ? `https://${hostname}` : `${application.name} is live.`,
	);
}
