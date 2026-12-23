import { readFile, writeFile } from "node:fs/promises";
import { type Api, listAllPages, type Page, send, teamContext } from "#/api";
import {
	CliError,
	confirmAction,
	isJson,
	note,
	printJson,
	printTable,
} from "#/cli";
import { parseZoneFile } from "#/zone";

type DomainZone = {
	id: string;
	team_id: string;
	name: string;
	source: "registered" | "external" | "transfer";
	cloudflare_zone_id: string | null;
	zone_status: "pending" | "active" | "moved";
	nameservers: string[];
	dnssec: "off" | "pending" | "active";
	created_at: string;
	updated_at: string;
	registration?: {
		domain_id: string;
		status:
			| "pending"
			| "active"
			| "expired"
			| "transfer_pending"
			| "transferred_out";
		expires_at: string | null;
		auto_renew: boolean;
		privacy: boolean;
		locked: boolean;
	} | null;
};

type DnsRecord = {
	id: string;
	name: string;
	type: string;
	content: string;
	proxied?: boolean;
	ttl: number;
	priority?: number | null;
	comment?: string | null;
	created_on?: string;
	modified_on?: string;
};

type DnsRecordList = {
	records: DnsRecord[];
	page: number;
	perPage: number;
	totalCount: number;
	totalPages: number;
};

const ZONE_STATUSES = [
	"pending",
	"active",
	"moved",
	"expired",
	"transfer_pending",
	"transferred_out",
] as const;

function parseZoneStatus(status?: string) {
	if (status === undefined) return undefined;
	const match = ZONE_STATUSES.find((entry) => entry === status);
	if (!match) {
		throw new CliError(`--status must be one of: ${ZONE_STATUSES.join(", ")}.`);
	}
	return match;
}

async function fetchAllDnsRecords(
	api: Api,
	name: string,
	query: { type?: string; search?: string },
	pageNumber = 1,
	acc: DnsRecord[] = [],
): Promise<DnsRecord[]> {
	const response = await send<DnsRecordList>(
		api.GET("/domains/{name}/dns", {
			params: {
				path: { name },
				query: { page: pageNumber, perPage: 100, ...query },
			},
		}),
	);
	const combined = [...acc, ...response.records];
	if (pageNumber >= response.totalPages) return combined;
	return fetchAllDnsRecords(api, name, query, pageNumber + 1, combined);
}

export async function listDnsZones(options: {
	search?: string;
	status?: string;
}) {
	const status = parseZoneStatus(options.status);
	const { api } = await teamContext();
	const items = await listAllPages((cursor) =>
		send<Page<DomainZone>>(
			api.GET("/domains", {
				params: {
					query: {
						cursor,
						limit: 100,
						search: options.search,
						status,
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
		note("No domains yet. Add one with `fetan dns add <name>`.");
		return;
	}
	printTable(
		["NAME", "SOURCE", "ZONE STATUS", "DNSSEC", "NAMESERVERS"],
		items.map((zone) => [
			zone.name,
			zone.source,
			zone.zone_status,
			zone.dnssec,
			zone.nameservers.length > 0 ? zone.nameservers.join(", ") : "-",
		]),
	);
}

export async function getDnsZone(name: string) {
	const { api } = await teamContext();
	const zone = await send<DomainZone>(
		api.GET("/domains/{name}", {
			params: { path: { name } },
		}),
	);
	if (isJson()) {
		printJson(zone);
		return;
	}
	printTable(
		["FIELD", "VALUE"],
		[
			["id", zone.id],
			["name", zone.name],
			["source", zone.source],
			["zone_status", zone.zone_status],
			["dnssec", zone.dnssec],
			[
				"nameservers",
				zone.nameservers.length > 0 ? zone.nameservers.join(", ") : "-",
			],
			...(zone.registration
				? [
						["registration", zone.registration.status],
						["expires_at", zone.registration.expires_at ?? "-"],
					]
				: []),
			["created_at", zone.created_at],
		],
	);
}

export async function addDnsZone(name: string) {
	const { api } = await teamContext();
	const created = await send<DomainZone>(
		api.POST("/domains", {
			body: { name },
		}),
	);
	if (isJson()) {
		printJson(created);
		return;
	}
	console.log(`Added ${created.name} (${created.id}).`);
	if (created.nameservers.length > 0) {
		note(`Nameservers: ${created.nameservers.join(", ")}`);
	}
}

export async function removeDnsZone(name: string) {
	const { api } = await teamContext();
	await confirmAction(`Remove domain ${name}?`);
	const removed = await send<{ id: string; name: string }>(
		api.DELETE("/domains/{name}", {
			params: { path: { name } },
		}),
	);
	if (isJson()) {
		printJson({ removed: true, id: removed.id, name: removed.name });
		return;
	}
	console.log(`Removed ${removed.name}.`);
}

export async function listDnsRecords(
	name: string,
	options: { type?: string; search?: string; page?: string },
) {
	const pageNumber =
		options.page === undefined ? undefined : Number(options.page);
	if (
		pageNumber !== undefined &&
		(!Number.isInteger(pageNumber) || pageNumber < 1)
	) {
		throw new CliError("--page must be a positive integer.");
	}
	const { api } = await teamContext();
	const pageResponse =
		pageNumber === undefined
			? undefined
			: await send<DnsRecordList>(
					api.GET("/domains/{name}/dns", {
						params: {
							path: { name },
							query: {
								page: pageNumber,
								perPage: 100,
								type: options.type,
								search: options.search,
							},
						},
					}),
				);
	const records =
		pageResponse?.records ??
		(await fetchAllDnsRecords(api, name, {
			type: options.type,
			search: options.search,
		}));
	if (isJson()) {
		printJson(records);
		return;
	}
	if (records.length === 0) {
		note(`No DNS records found for ${name}.`);
		return;
	}
	printTable(
		["ID", "TYPE", "NAME", "CONTENT", "TTL", "PROXIED", "PRIORITY"],
		records.map((record) => [
			record.id,
			record.type,
			record.name,
			record.content,
			String(record.ttl),
			record.proxied ? "yes" : "no",
			record.priority !== undefined && record.priority !== null
				? String(record.priority)
				: "-",
		]),
	);
	if (pageResponse && pageResponse.totalPages > 1) {
		note(
			`Page ${pageResponse.page} of ${pageResponse.totalPages} (${pageResponse.totalCount} total)`,
		);
	}
}

export async function addDnsRecord(
	domain: string,
	options: {
		type: string;
		name: string;
		content: string;
		ttl?: string;
		proxied?: boolean;
		priority?: string;
		comment?: string;
	},
) {
	const ttl = options.ttl === undefined ? undefined : Number(options.ttl);
	if (
		ttl !== undefined &&
		(!Number.isInteger(ttl) || ttl < 1 || ttl > 86_400)
	) {
		throw new CliError("--ttl must be an integer between 1 and 86400.");
	}
	const priority =
		options.priority === undefined ? undefined : Number(options.priority);
	if (
		priority !== undefined &&
		(!Number.isInteger(priority) || priority < 0 || priority > 65_535)
	) {
		throw new CliError("--priority must be an integer between 0 and 65535.");
	}
	const { api } = await teamContext();
	const created = await send<DnsRecord>(
		api.POST("/domains/{name}/dns", {
			params: { path: { name: domain } },
			body: {
				record: {
					type: options.type,
					name: options.name,
					content: options.content,
					...(ttl !== undefined ? { ttl } : {}),
					...(options.proxied !== undefined
						? { proxied: options.proxied }
						: {}),
					...(priority !== undefined ? { priority } : {}),
					...(options.comment !== undefined
						? { comment: options.comment }
						: {}),
				},
			},
		}),
	);
	if (isJson()) {
		printJson(created);
		return;
	}
	console.log(
		`Created ${created.type} record ${created.name} (${created.id}).`,
	);
}

export async function removeDnsRecord(domain: string, id: string) {
	const { api } = await teamContext();
	await confirmAction(`Delete DNS record ${id} on ${domain}?`);
	await send(
		api.DELETE("/domains/{name}/dns/{id}", {
			params: { path: { name: domain, id } },
		}),
	);
	if (isJson()) {
		printJson({ deleted: true, domain, id });
		return;
	}
	console.log(`Deleted DNS record ${id} on ${domain}.`);
}

export async function importDnsRecords(domain: string, file: string) {
	const content = await readFile(file, "utf8").catch(() => {
		throw new CliError(`Couldn't read ${file}.`);
	});
	const { records, skipped } = parseZoneFile(content, domain);
	for (const line of skipped) {
		note(`Skipped line ${line.line}: ${line.reason}.`);
	}
	if (records.length === 0) {
		throw new CliError(`${file} has no records to import.`);
	}
	const { api } = await teamContext();
	const result = await send<{ added: number }>(
		api.POST("/domains/{name}/dns/import", {
			params: { path: { name: domain } },
			body: { records },
		}),
	);
	if (isJson()) {
		printJson({ ...result, skipped });
		return;
	}
	console.log(`Imported ${result.added} record(s) into ${domain}.`);
}

export async function exportDnsRecords(domain: string, file?: string) {
	const { api } = await teamContext();
	const content = await send<string>(
		api.GET("/domains/{name}/dns/export", {
			params: { path: { name: domain } },
		}),
	);
	if (file) {
		await writeFile(file, content, "utf8");
		if (isJson()) {
			printJson({ domain, file, bytes: Buffer.byteLength(content, "utf8") });
			return;
		}
		console.log(`Exported DNS zone for ${domain} to ${file}.`);
		return;
	}
	if (isJson()) {
		printJson({ domain, content });
		return;
	}
	process.stdout.write(content.endsWith("\n") ? content : `${content}\n`);
}
