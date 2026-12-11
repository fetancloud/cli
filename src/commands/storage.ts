import { readFile, writeFile } from "node:fs/promises";
import { extname } from "node:path";
import { type Api, listAllPages, type Page, send, teamContext } from "#/api";
import {
	CliError,
	confirmAction,
	formatBytes,
	isJson,
	note,
	pick,
	printJson,
	printTable,
} from "#/cli";

type Region = {
	id: string;
	code: string;
	name: string;
	status: string;
};

type StorageBucket = {
	id: string;
	name: string;
	region_code: string;
	region_name: string;
	usage_bytes: number;
	usage_objects: number;
	visibility: "private" | "public";
	created_at: string;
};

type StorageObjectItem =
	| { kind: "folder"; prefix: string; name: string }
	| {
			kind: "object";
			key: string;
			name: string;
			size: number;
			last_modified: string;
			etag: string;
	  };

type UploadTarget =
	| { stored: true }
	| { stored: false; url: string; headers: Record<string, string> };

type StorageKey = {
	id: string;
	name: string;
	permission: "read" | "read_write";
	all_buckets: boolean;
	access_key_id: string;
	buckets: { id: string; name: string }[];
	created_at: string;
};

type CreatedStorageKey = {
	id: string;
	name: string;
	access_key_id: string;
	secret: string;
};

type RemoteTarget = {
	bucket: string;
	key: string;
};

const CONTENT_TYPES: Record<string, string> = {
	".css": "text/css",
	".csv": "text/csv",
	".gif": "image/gif",
	".gz": "application/gzip",
	".html": "text/html",
	".jpeg": "image/jpeg",
	".jpg": "image/jpeg",
	".js": "application/javascript",
	".json": "application/json",
	".md": "text/markdown",
	".mjs": "application/javascript",
	".pdf": "application/pdf",
	".png": "image/png",
	".svg": "image/svg+xml",
	".txt": "text/plain",
	".wasm": "application/wasm",
	".webp": "image/webp",
	".xml": "application/xml",
	".zip": "application/zip",
};

function contentTypeFor(key: string) {
	return (
		CONTENT_TYPES[extname(key).toLowerCase()] ?? "application/octet-stream"
	);
}

function listAllBuckets(api: Api, search?: string) {
	return listAllPages((cursor) =>
		send<Page<StorageBucket>>(
			api.GET("/storage/buckets", {
				params: { query: { cursor, limit: 100, search } },
			}),
		),
	);
}

async function resolveBucket(api: Api, idOrName: string) {
	const buckets = await listAllBuckets(api);
	const found = buckets.find(
		(bucket) => bucket.id === idOrName || bucket.name === idOrName,
	);
	if (!found) throw new CliError(`Bucket ${idOrName} was not found.`);
	return found;
}

export function parseRemote(spec: string): RemoteTarget | null {
	if (/^[A-Za-z]:[\\/]/.test(spec)) return null;
	if (spec.startsWith("fetan://")) {
		const rest = spec.slice(8);
		const slash = rest.indexOf("/");
		if (slash < 1 || slash === rest.length - 1) {
			throw new CliError(
				`Invalid remote path ${spec}. Expected fetan://<bucket>/<key>.`,
			);
		}
		return { bucket: rest.slice(0, slash), key: rest.slice(slash + 1) };
	}
	if (
		!spec.startsWith("/") &&
		!spec.startsWith("./") &&
		!spec.startsWith("../")
	) {
		const colon = spec.indexOf(":");
		if (colon > 1 && colon < spec.length - 1) {
			return { bucket: spec.slice(0, colon), key: spec.slice(colon + 1) };
		}
		if (colon !== -1) {
			throw new CliError(
				`Invalid remote path ${spec}. Expected <bucket>:<key>.`,
			);
		}
	}
	return null;
}

async function readLocalInput(path: string) {
	if (path === "-") {
		const chunks: Buffer[] = [];
		for await (const chunk of process.stdin) {
			chunks.push(typeof chunk === "string" ? Buffer.from(chunk) : chunk);
		}
		return Buffer.concat(chunks);
	}
	return readFile(path).catch(() => {
		throw new CliError(`Couldn't read ${path}.`);
	});
}

export async function listBuckets(options: { search?: string } = {}) {
	const { api } = await teamContext();
	const buckets = await listAllBuckets(api, options.search);
	if (isJson()) {
		printJson(buckets);
		return;
	}
	if (buckets.length === 0) {
		note(
			"No buckets yet. Create one with `fetan storage buckets create <name>`.",
		);
		return;
	}
	printTable(
		["ID", "NAME", "REGION", "OBJECTS", "SIZE", "VISIBILITY"],
		buckets.map((bucket) => [
			bucket.id,
			bucket.name,
			bucket.region_code,
			String(bucket.usage_objects),
			formatBytes(bucket.usage_bytes),
			bucket.visibility,
		]),
	);
}

export async function createBucket(
	name: string,
	options: { region?: string } = {},
) {
	const { api } = await teamContext();
	const regions = await send<Region[]>(api.GET("/regions"));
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

	const created = await send<{
		id: string;
		name: string;
		region_id: string;
		region_code: string;
		created_at: string;
	}>(
		api.POST("/storage/buckets", {
			body: { name, region_id: region.id },
		}),
	);
	if (isJson()) {
		printJson(created);
		return;
	}
	console.log(
		`Created ${created.name} (${created.id}) in ${created.region_code}.`,
	);
}

export async function removeBucket(idOrName: string) {
	const { api } = await teamContext();
	const bucket = await resolveBucket(api, idOrName);
	await confirmAction(`Delete bucket ${bucket.name} (${bucket.id})?`);
	const removed = await send<{ id: string; name: string }>(
		api.DELETE("/storage/buckets/{id}", {
			params: { path: { id: bucket.id } },
		}),
	);
	if (isJson()) {
		printJson({ deleted: true, id: removed.id, name: removed.name });
		return;
	}
	console.log(`Deleted ${bucket.name}.`);
}

export async function listObjects(
	bucketIdOrName: string,
	prefix?: string,
	options: { search?: string } = {},
) {
	const { api } = await teamContext();
	const bucket = await resolveBucket(api, bucketIdOrName);
	const normalizedPrefix = prefix
		? prefix.endsWith("/")
			? prefix
			: `${prefix}/`
		: undefined;
	const items = await listAllPages((cursor) =>
		send<Page<StorageObjectItem>>(
			api.GET("/storage/buckets/{bucketId}/objects", {
				params: {
					path: { bucketId: bucket.id },
					query: {
						prefix: normalizedPrefix,
						search: options.search,
						cursor,
						limit: 1000,
					},
				},
			}),
		),
	);
	if (isJson()) {
		printJson(items);
		return;
	}
	if (items.length === 0) {
		note(
			`No objects in ${bucket.name}${normalizedPrefix ? `/${normalizedPrefix}` : ""}.`,
		);
		return;
	}
	printTable(
		["TYPE", "KEY", "SIZE", "MODIFIED"],
		items.map((item) =>
			item.kind === "folder"
				? ["dir", item.prefix, "-", "-"]
				: ["file", item.key, formatBytes(item.size), item.last_modified],
		),
	);
}

export async function copyObject(src: string, dst: string) {
	const srcRemote = parseRemote(src);
	const dstRemote = parseRemote(dst);
	if (srcRemote && dstRemote) {
		throw new CliError("Either source or destination must be a local path.");
	}
	if (dstRemote) {
		const { api } = await teamContext();
		const body = await readLocalInput(src);
		const bucket = await resolveBucket(api, dstRemote.bucket);
		const upload = await send<UploadTarget>(
			api.POST("/storage/buckets/{bucketId}/objects/upload", {
				params: { path: { bucketId: bucket.id } },
				body: {
					key: dstRemote.key,
					content_type: contentTypeFor(dstRemote.key),
					size: body.byteLength,
				},
			}),
		);
		if (!upload.stored) {
			const uploaded = await fetch(upload.url, {
				method: "PUT",
				headers: upload.headers,
				body,
			});
			if (!uploaded.ok) {
				throw new CliError(`The upload failed with status ${uploaded.status}.`);
			}
		}
		if (isJson()) {
			printJson({
				bucket: bucket.name,
				key: dstRemote.key,
				size: body.byteLength,
			});
			return;
		}
		console.log(
			`Uploaded ${src === "-" ? "stdin" : src} to fetan://${bucket.name}/${dstRemote.key} (${formatBytes(body.byteLength)}).`,
		);
		return;
	}
	if (!srcRemote) {
		throw new CliError(
			"Either source or destination must be remote (fetan://<bucket>/<key> or <bucket>:<key>).",
		);
	}

	const { api } = await teamContext();
	const bucket = await resolveBucket(api, srcRemote.bucket);
	const download = await send<{ url: string }>(
		api.POST("/storage/buckets/{bucketId}/objects/download", {
			params: { path: { bucketId: bucket.id } },
			body: { key: srcRemote.key },
		}),
	);
	const response = await fetch(download.url);
	if (!response.ok) {
		throw new CliError(`The download failed with status ${response.status}.`);
	}
	const data = Buffer.from(await response.arrayBuffer());
	if (dst === "-") {
		process.stdout.write(data);
		return;
	}
	await writeFile(dst, data).catch(() => {
		throw new CliError(`Couldn't write ${dst}.`);
	});
	if (isJson()) {
		printJson({
			bucket: bucket.name,
			key: srcRemote.key,
			file: dst,
			size: data.byteLength,
		});
		return;
	}
	console.log(
		`Downloaded fetan://${bucket.name}/${srcRemote.key} to ${dst} (${formatBytes(data.byteLength)}).`,
	);
}

export async function removeObjects(
	bucketIdOrName: string,
	keys: string[],
	options: { prefix?: boolean } = {},
) {
	if (keys.length === 0) {
		throw new CliError("Pass at least one key or prefix to delete.");
	}
	const { api } = await teamContext();
	const bucket = await resolveBucket(api, bucketIdOrName);
	await confirmAction(
		options.prefix
			? `Delete prefix(es) ${keys.join(", ")} in ${bucket.name}?`
			: `Delete ${keys.length} object(s) in ${bucket.name}?`,
	);
	const prefixes = options.prefix
		? keys.map((entry) => {
				if (entry === "" || entry === "/") {
					throw new CliError("Prefix cannot be empty.");
				}
				return entry.endsWith("/") ? entry : `${entry}/`;
			})
		: [];
	const removed = await send<{ keys: string[]; prefixes: string[] }>(
		api.POST("/storage/buckets/{bucketId}/objects/remove", {
			params: { path: { bucketId: bucket.id } },
			body: {
				keys: options.prefix ? [] : keys,
				prefixes,
			},
		}),
	);
	if (isJson()) {
		printJson({ deleted: true, ...removed });
		return;
	}
	console.log(
		`Deleted ${keys.length} ${options.prefix ? "prefix(es)" : "object(s)"} from ${bucket.name}.`,
	);
}

export async function listStorageKeys(options: { bucket?: string } = {}) {
	const { api } = await teamContext();
	const bucketId = options.bucket
		? (await resolveBucket(api, options.bucket)).id
		: undefined;
	const keys = await listAllPages((cursor) =>
		send<Page<StorageKey>>(
			api.GET("/storage/keys", {
				params: { query: { bucketId, cursor, limit: 100 } },
			}),
		),
	);
	if (isJson()) {
		printJson(keys);
		return;
	}
	if (keys.length === 0) {
		note("No storage keys yet. Create one with `fetan storage keys create`.");
		return;
	}
	printTable(
		["ID", "NAME", "ACCESS KEY ID", "PERMISSION", "BUCKETS", "CREATED"],
		keys.map((key) => [
			key.id,
			key.name,
			key.access_key_id,
			key.permission,
			key.all_buckets
				? "all"
				: key.buckets.map((bucket) => bucket.name).join(", ") || "-",
			key.created_at,
		]),
	);
}

export async function createStorageKey(options: {
	name: string;
	permission?: "read" | "read_write";
	bucket?: string[];
}) {
	const permission = options.permission ?? "read";
	if (permission !== "read" && permission !== "read_write") {
		throw new CliError("--permission must be read or read_write.");
	}
	const { api } = await teamContext();
	const requested = options.bucket;
	const buckets =
		requested && requested.length > 0
			? await (async () => {
					const all = await listAllBuckets(api);
					return requested.map((idOrName) => {
						const found = all.find(
							(entry) => entry.id === idOrName || entry.name === idOrName,
						);
						if (!found) {
							throw new CliError(`Bucket ${idOrName} was not found.`);
						}
						return found.id;
					});
				})()
			: ("all" as const);

	const [created, host] = await Promise.all([
		send<CreatedStorageKey>(
			api.POST("/storage/keys", {
				body: { name: options.name, permission, buckets },
			}),
		),
		send<string>(api.GET("/storage/host")),
	]);
	if (isJson()) {
		printJson(created);
		return;
	}
	console.log(`Created ${created.name} (${created.id}).`);
	printTable(
		["FIELD", "VALUE"],
		[
			["access_key_id", created.access_key_id],
			["secret_key", created.secret],
			["endpoint", `https://${host}`],
		],
	);
	note("Save the secret key now — it won't be shown again.");
}

export async function revokeStorageKey(id: string) {
	const { api } = await teamContext();
	await confirmAction(`Revoke storage key ${id}?`);
	const revoked = await send<{ id: string; name: string }>(
		api.DELETE("/storage/keys/{id}", {
			params: { path: { id } },
		}),
	);
	if (isJson()) {
		printJson({ revoked: true, id: revoked.id, name: revoked.name });
		return;
	}
	console.log(`Revoked ${revoked.name} (${revoked.id}).`);
}
