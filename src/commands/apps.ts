import { basename } from "node:path";
import { isCancel, text } from "@clack/prompts";
import {
	type Api,
	type Application,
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
	pick,
	printJson,
	printTable,
	type Size,
	SIZES,
} from "#/cli";
import { deleteProject, readOptionalProject } from "#/store";
import { createArchive } from "#/zip";

type Region = {
	id: string;
	code: string;
	name: string;
	status: string;
};

type Instance = {
	id: string;
	workload_id: string;
	name: string;
	workload_name: string;
	status: string;
	node: string | null;
	started_at: string | null;
};

export type CreateAppOptions = {
	name?: string;
	region?: string;
	type?: "service" | "worker";
	image?: string;
	size?: string;
	port?: string;
	dir?: string;
	command?: string;
	buildCommand?: string;
	dockerfile?: string;
	deploy?: boolean;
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

export async function listAllApps(
	api: Api,
	query?: { search?: string; status?: string },
) {
	return listAllPages((cursor) =>
		send<Page<Application>>(
			api.GET("/applications", {
				params: {
					query: {
						cursor,
						limit: 100,
						search: query?.search,
						status: query?.status as never,
					},
				},
			}),
		),
	);
}

export async function uploadSourceArchive(
	api: Api,
	regionId: string,
	dir: string,
) {
	const archive = await createArchive(dir);
	note(`Uploading ${(archive.byteLength / 1_048_576).toFixed(1)} MB`);
	const upload = await send<{
		url: string;
		headers: Record<string, string>;
		object: string;
	}>(
		api.POST("/uploads", {
			body: {
				regionId,
				filename: "source.zip",
				size: archive.byteLength,
			},
		}),
	);
	const uploaded = await fetch(upload.url, {
		method: "PUT",
		headers: upload.headers,
		body: archive,
	});
	if (!uploaded.ok) {
		throw new CliError(`The upload failed with status ${uploaded.status}.`);
	}
	return upload.object;
}

export async function createApp(options: CreateAppOptions) {
	const { api, teamId } = await teamContext();
	const name =
		options.name ??
		(await promptText(
			"Application name",
			basename(options.dir ?? process.cwd()).toLowerCase(),
		));
	const type = options.type ?? "service";
	const size = (options.size ?? "micro") as Size;
	if (!SIZES.includes(size)) {
		throw new CliError(`--size must be one of: ${SIZES.join(", ")}.`);
	}
	const regions = await send<Region[]>(api.GET("/regions"));
	const activeRegions = regions.filter((region) => region.status === "active");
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

	const port = options.port === undefined ? undefined : Number(options.port);
	if (
		port !== undefined &&
		(!Number.isInteger(port) || port < 1 || port > 65535)
	) {
		throw new CliError("--port must be an integer between 1 and 65535.");
	}

	const source = options.image
		? (() => {
				const lastColon = options.image.lastIndexOf(":");
				const lastSlash = options.image.lastIndexOf("/");
				const hasTag = lastColon > lastSlash;
				return {
					type: "image" as const,
					image: hasTag ? options.image.slice(0, lastColon) : options.image,
					tag: hasTag ? options.image.slice(lastColon + 1) : "latest",
				};
			})()
		: {
				type: "archive" as const,
				object: await uploadSourceArchive(
					api,
					region.id,
					options.dir ?? process.cwd(),
				),
				filename: "source.zip",
				root_dir: "",
				build: {
					command: options.buildCommand ?? "",
					builder: options.dockerfile
						? ({ type: "dockerfile", path: options.dockerfile } as const)
						: ({ type: "fetanpack" } as const),
				},
			};

	const created = await send<{ id: string }>(
		api.POST("/applications", {
			body: {
				regionId: region.id,
				name,
				type,
				source,
				...(type === "worker" ? { trigger: { type: "always" as const } } : {}),
				...(options.deploy === false ? { deploy: false } : {}),
				workload: {
					size,
					spec: {
						command: options.command ? options.command.trim().split(/\s+/) : [],
						ports:
							type === "service" && port !== undefined
								? [{ port, protocol: "http" as const }]
								: [],
						restart: { policy: "always" as const },
					},
					scale:
						type === "service"
							? [{ type: "http" as const, target_concurrency: 10 }]
							: [{ type: "cpu" as const, target_utilization: 70 }],
					minReplicas: 1,
					maxReplicas: 1,
				},
			},
		}),
	);
	return { api, teamId, id: created.id, name, region };
}

export async function listApps(options: {
	search?: string;
	status?: string;
	limit?: string;
}) {
	const { api } = await teamContext();
	if (options.limit) {
		const limit = Number(options.limit);
		const page = await send<Page<Application>>(
			api.GET("/applications", {
				params: {
					query: {
						limit,
						search: options.search,
						status: options.status as never,
					},
				},
			}),
		);
		renderApps(page.items);
		return;
	}
	const items = await listAllApps(api, {
		search: options.search,
		status: options.status,
	});
	renderApps(items);
}

function renderApps(items: Application[]) {
	if (isJson()) {
		printJson(items);
		return;
	}
	if (items.length === 0) {
		note("No applications yet. Create one with `fetan init`.");
		return;
	}
	printTable(
		["ID", "NAME", "STATUS", "TYPE", "URL"],
		items.map((item) => {
			const hostname = item.primary_hostname ?? item.generated_hostname;
			return [
				item.id,
				item.name,
				item.status,
				item.application.type,
				hostname ? `https://${hostname}` : "-",
			];
		}),
	);
}

export async function getApp(id?: string) {
	const { api, applicationId } = await linked(id);
	const [application, instances] = await Promise.all([
		send<Application>(
			api.GET("/applications/{id}", {
				params: { path: { id: applicationId } },
			}),
		),
		send<Instance[]>(
			api.GET("/applications/{id}/instances", {
				params: { path: { id: applicationId } },
			}),
		),
	]);
	if (isJson()) {
		printJson({ ...application, instances });
		return;
	}
	const hostname =
		application.primary_hostname ?? application.generated_hostname;
	const primary = application.workloads[0];
	printTable(
		["FIELD", "VALUE"],
		[
			["id", application.id],
			["name", application.name],
			["status", application.status],
			["type", application.application.type],
			["source", application.application.source.type],
			["url", hostname ? `https://${hostname}` : "-"],
			[
				"replicas",
				primary ? `${primary.min_replicas}-${primary.max_replicas}` : "-",
			],
			[
				"size",
				primary?.size ??
					(primary ? `${primary.vcpu}vCPU/${primary.memory_mb}MB` : "-"),
			],
			["live deployment", application.live_deployment_id ?? "-"],
			...(application.deployment &&
			application.deployment.id !== application.live_deployment_id
				? [
						[
							"latest deployment",
							`${application.deployment.id} (${application.deployment.status})`,
						],
					]
				: []),
		],
	);
	if (instances.length > 0) {
		console.log("");
		printTable(
			["INSTANCE", "WORKLOAD", "STATUS", "NODE", "STARTED"],
			instances.map((instance) => [
				instance.name,
				instance.workload_name,
				instance.status,
				instance.node ?? "-",
				instance.started_at ?? "-",
			]),
		);
	}
}

export async function createAppCommand(options: CreateAppOptions) {
	const created = await createApp(options);
	if (isJson()) {
		printJson({ id: created.id, name: created.name });
		return;
	}
	console.log(`Created ${created.name} (${created.id}).`);
}

export async function pauseApp(id?: string) {
	const { api, applicationId } = await linked(id);
	const result = await send<{ id: string; name: string }>(
		api.POST("/applications/{id}/pause", {
			params: { path: { id: applicationId } },
		}),
	);
	if (isJson()) {
		printJson(result);
		return;
	}
	console.log(`Paused ${result.name}.`);
}

export async function resumeApp(id?: string) {
	const { api, applicationId } = await linked(id);
	const result = await send<{ id: string; name: string }>(
		api.POST("/applications/{id}/resume", {
			params: { path: { id: applicationId } },
		}),
	);
	if (isJson()) {
		printJson(result);
		return;
	}
	console.log(`Resumed ${result.name}.`);
}

export async function scaleApp(
	id: string | undefined,
	options: { min?: string; max?: string; size?: string; workload?: string },
) {
	const { api, applicationId } = await linked(id);
	const application = await send<Application>(
		api.GET("/applications/{id}", { params: { path: { id: applicationId } } }),
	);
	const workload = options.workload
		? application.workloads.find(
				(w) => w.id === options.workload || w.name === options.workload,
			)
		: application.workloads[0];
	if (!workload)
		throw new CliError("Workload was not found on this application.");
	const minReplicas =
		options.min !== undefined ? Number(options.min) : workload.min_replicas;
	const maxReplicas =
		options.max !== undefined ? Number(options.max) : workload.max_replicas;
	if (!Number.isInteger(minReplicas) || !Number.isInteger(maxReplicas)) {
		throw new CliError("--min and --max must be integers.");
	}
	const size = (options.size ?? workload.size ?? undefined) as Size | undefined;
	if (size && !SIZES.includes(size)) {
		throw new CliError(`--size must be one of: ${SIZES.join(", ")}.`);
	}
	const result = await send(
		api.PUT("/workloads/{workloadId}/scaling", {
			params: { path: { workloadId: workload.id } },
			body: {
				minReplicas,
				maxReplicas,
				scale: workload.scale as never,
				...(size ? { size } : {}),
			},
		}),
	);
	if (isJson()) {
		printJson(result);
		return;
	}
	console.log(
		`Updated ${workload.name}: ${minReplicas}-${maxReplicas} replica(s)${size ? `, size ${size}` : ""}.`,
	);
}

export async function removeApp(id?: string) {
	const { api, applicationId } = await linked(id);
	const application = await send<Application>(
		api.GET("/applications/{id}", { params: { path: { id: applicationId } } }),
	);
	await confirmAction(
		`Delete application ${application.name} (${application.id})?`,
	);
	await send(
		api.DELETE("/applications/{id}", {
			params: { path: { id: application.id } },
		}),
	);
	const project = await readOptionalProject();
	if (project?.applicationId === application.id) await deleteProject();
	if (isJson()) {
		printJson({ deleted: true, id: application.id, name: application.name });
		return;
	}
	console.log(`Deleted ${application.name}.`);
}
