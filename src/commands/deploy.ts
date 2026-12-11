import { scheduler } from "node:timers/promises";
import { type Application, linked, send } from "#/api";
import { CliError, note } from "#/cli";
import { drain } from "#/commands/logs";
import { createArchive } from "#/zip";

type Deployment = {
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

export async function deploy() {
	const { api, applicationId } = await linked();
	const path = { id: applicationId };
	const application = await send<Application>(
		api.GET("/applications/{id}", { params: { path } }),
	);
	const source = application.application.source;
	// an archive deploy replaces the source, which would disconnect the repository.
	if (source.type === "git") {
		throw new CliError(
			`${application.name} deploys from ${source.repository}. Push to it instead.`,
		);
	}
	const archive = await createArchive(process.cwd());
	note(`Uploading ${(archive.byteLength / 1_048_576).toFixed(1)} MB`);
	const upload = await send<{
		url: string;
		headers: Record<string, string>;
		object: string;
	}>(
		api.POST("/uploads", {
			body: {
				regionId: application.region_id,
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
	// deploy: true always starts a deployment.
	const started = await send<{ deploymentId: string }>(
		api.PATCH("/applications/{id}", {
			params: { path },
			body: {
				source: {
					type: "archive",
					object: upload.object,
					filename: "source.zip",
					...(source.type === "archive"
						? { root_dir: source.root_dir, build: source.build }
						: { root_dir: "", build: { command: "" } }),
				},
				deploy: true,
			},
		}),
	);
	note(`Deploying ${application.name}`);
	let cursor: string | undefined;
	for (;;) {
		const deployment = await send<Deployment>(
			api.GET("/deployments/{deploymentId}", {
				params: { path: { deploymentId: started.deploymentId } },
			}),
		);
		if (deployment.build) {
			cursor = await drain(api, applicationId, cursor, {
				source: "build",
				buildId: deployment.build.id,
			});
		}
		if (deployment.status === "live") break;
		if (["failed", "canceled", "superseded"].includes(deployment.status)) {
			throw new CliError(
				deployment.error ?? `Deployment ${deployment.status}.`,
			);
		}
		await scheduler.wait(2000);
	}
	const hostname =
		application.primary_hostname ?? application.generated_hostname;
	console.log(
		hostname ? `https://${hostname}` : `${application.name} is live.`,
	);
}
