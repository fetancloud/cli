import { type Api, linked, listAllPages, type Page, send } from "#/api";
import {
	CliError,
	confirmAction,
	isJson,
	note,
	parsePositiveInt,
	printJson,
	printTable,
} from "#/cli";

type Volume = {
	id: string;
	name: string;
	size_mb: number;
	status: string;
	mount_path: string;
	workload_id: string | null;
	waiting_for_app: boolean;
	created_at: string;
};

type VolumeSnapshot = {
	id: string;
	kind: string;
	status: string;
	error: string | null;
	size_gb: number | null;
	created_at: string;
};

async function resolveVolume(
	api: Api,
	applicationId: string,
	volumeIdOrName: string,
) {
	const volumes = await send<Volume[]>(
		api.GET("/applications/{id}/volumes", {
			params: { path: { id: applicationId } },
		}),
	);
	const volume =
		volumes.find((entry) => entry.id === volumeIdOrName) ??
		volumes.find((entry) => entry.name === volumeIdOrName);
	if (!volume) {
		throw new CliError(
			`Volume ${volumeIdOrName} was not found on this application.`,
		);
	}
	return volume;
}

export async function listVolumes() {
	const { api, applicationId } = await linked();
	const volumes = await send<Volume[]>(
		api.GET("/applications/{id}/volumes", {
			params: { path: { id: applicationId } },
		}),
	);
	if (isJson()) {
		printJson(volumes);
		return;
	}
	if (volumes.length === 0) {
		note("No volumes yet. Create one with `fetan volumes create`.");
		return;
	}
	printTable(
		["ID", "NAME", "SIZE", "MOUNT", "STATUS", "CREATED"],
		volumes.map((volume) => [
			volume.id,
			volume.name,
			`${volume.size_mb / 1024} GB`,
			volume.mount_path,
			volume.status,
			volume.created_at,
		]),
	);
}

export async function createVolume(options: {
	name: string;
	mount: string;
	size: string;
}) {
	const sizeMb = parsePositiveInt(options.size, "--size") * 1024;
	const { api, applicationId } = await linked();
	const created = await send<Volume>(
		api.POST("/applications/{id}/volumes", {
			params: { path: { id: applicationId } },
			body: {
				name: options.name,
				sizeMb,
				mountPath: options.mount,
			},
		}),
	);
	if (isJson()) {
		printJson(created);
		return;
	}
	console.log(
		`Created volume ${created.name} (${created.id}) attached to ${applicationId} at ${options.mount}.`,
	);
}

export async function resizeVolume(
	volumeIdOrName: string,
	options: { size: string },
) {
	const sizeMb = parsePositiveInt(options.size, "--size") * 1024;
	const { api, applicationId } = await linked();
	const volume = await resolveVolume(api, applicationId, volumeIdOrName);
	const resized = await send<Volume>(
		api.POST("/volumes/{volumeId}/resize", {
			params: { path: { volumeId: volume.id } },
			body: { sizeMb },
		}),
	);
	if (isJson()) {
		printJson(resized);
		return;
	}
	console.log(`Resized ${volume.name} to ${options.size} GB.`);
}

export async function removeVolume(volumeIdOrName: string) {
	const { api, applicationId } = await linked();
	const volume = await resolveVolume(api, applicationId, volumeIdOrName);
	await confirmAction(`Delete volume ${volume.name} (${volume.id})?`);
	await send(
		api.DELETE("/applications/{id}/volumes/{volumeId}", {
			params: { path: { id: applicationId, volumeId: volume.id } },
		}),
	);
	if (isJson()) {
		printJson({ deleted: true, id: volume.id, name: volume.name });
		return;
	}
	console.log(`Deleted ${volume.name}.`);
}

export async function listVolumeSnapshots(volumeIdOrName: string) {
	const { api, applicationId } = await linked();
	const volume = await resolveVolume(api, applicationId, volumeIdOrName);
	const snapshots = await listAllPages((cursor) =>
		send<Page<VolumeSnapshot>>(
			api.GET("/volumes/{volumeId}/snapshots", {
				params: {
					path: { volumeId: volume.id },
					query: { cursor, limit: 100 },
				},
			}),
		),
	);
	if (isJson()) {
		printJson(snapshots);
		return;
	}
	if (snapshots.length === 0) {
		note(`No snapshots yet for ${volume.name}.`);
		return;
	}
	printTable(
		["ID", "KIND", "STATUS", "SIZE", "ERROR", "CREATED"],
		snapshots.map((snapshot) => [
			snapshot.id,
			snapshot.kind,
			snapshot.status,
			snapshot.size_gb !== null ? `${snapshot.size_gb} GB` : "-",
			snapshot.error ?? "-",
			snapshot.created_at,
		]),
	);
}

export async function createVolumeSnapshot(volumeIdOrName: string) {
	const { api, applicationId } = await linked();
	const volume = await resolveVolume(api, applicationId, volumeIdOrName);
	const snapshot = await send<VolumeSnapshot>(
		api.POST("/volumes/{volumeId}/snapshots", {
			params: { path: { volumeId: volume.id } },
		}),
	);
	if (isJson()) {
		printJson(snapshot);
		return;
	}
	console.log(`Created snapshot ${snapshot.id} for ${volume.name}.`);
}

export async function deleteVolumeSnapshot(
	volumeIdOrName: string,
	snapshotId: string,
) {
	const { api, applicationId } = await linked();
	const volume = await resolveVolume(api, applicationId, volumeIdOrName);
	await confirmAction(`Delete snapshot ${snapshotId} of ${volume.name}?`);
	await send(
		api.DELETE("/volumes/{volumeId}/snapshots/{snapshotId}", {
			params: { path: { volumeId: volume.id, snapshotId } },
		}),
	);
	if (isJson()) {
		printJson({ deleted: true, id: snapshotId, volumeId: volume.id });
		return;
	}
	console.log(`Deleted snapshot ${snapshotId}.`);
}

export async function restoreVolumeSnapshot(
	volumeIdOrName: string,
	snapshotId: string,
) {
	const { api, applicationId } = await linked();
	const volume = await resolveVolume(api, applicationId, volumeIdOrName);
	await confirmAction(`Restore ${volume.name} from snapshot ${snapshotId}?`);
	const restored = await send(
		api.POST("/volumes/{volumeId}/snapshots/{snapshotId}/restore", {
			params: { path: { volumeId: volume.id, snapshotId } },
		}),
	);
	if (isJson()) {
		printJson(restored);
		return;
	}
	console.log(`Restored ${volume.name} from snapshot ${snapshotId}.`);
}
