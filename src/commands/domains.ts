import { scheduler } from "node:timers/promises";
import { type Api, type Application, linked, send } from "#/api";
import {
	CliError,
	confirmAction,
	isJson,
	note,
	printJson,
	printTable,
} from "#/cli";

type Domain = {
	id: string;
	hostname: string;
	kind: "external" | "internal";
	port: number | null;
	primary: boolean;
	generated: boolean;
	verification: "pending" | "verified" | "failed";
	verification_token: string | null;
	certificate: "pending" | "issued" | "failed" | null;
};

const listDomains = (api: Api, resourceId: string) =>
	send<Domain[]>(
		api.GET("/applications/{resourceId}/domains", {
			params: { path: { resourceId } },
		}),
	);

function printDnsRecords(
	domain: Pick<Domain, "hostname" | "verification_token">,
	cnameTarget: string | null,
) {
	const rows: string[][] = [];
	if (cnameTarget) {
		rows.push(["CNAME", domain.hostname, cnameTarget]);
	}
	if (domain.verification_token) {
		rows.push([
			"TXT",
			`_fetan-challenge.${domain.hostname}`,
			domain.verification_token,
		]);
	}
	if (rows.length > 0) {
		console.log("");
		printTable(["TYPE", "NAME", "VALUE"], rows);
	}
}

export async function showDomains() {
	const { api, applicationId } = await linked();
	const [domains, application] = await Promise.all([
		listDomains(api, applicationId),
		send<Application>(
			api.GET("/applications/{id}", {
				params: { path: { id: applicationId } },
			}),
		),
	]);
	if (isJson()) {
		printJson(domains);
		return;
	}
	if (domains.length === 0) {
		note("No domains yet. Add one with `fetan domains add <hostname>`.");
		return;
	}
	printTable(
		["HOSTNAME", "KIND", "VERIFICATION", "CERTIFICATE", "PRIMARY"],
		domains.map((domain) => [
			domain.hostname,
			domain.generated ? "generated" : domain.kind,
			domain.verification,
			domain.certificate ?? "-",
			domain.primary ? "yes" : "",
		]),
	);
	const pending = domains.filter(
		(domain) =>
			domain.kind === "external" && domain.verification !== "verified",
	);
	pending.forEach((domain) => {
		note(`\nDNS records for ${domain.hostname}:`);
		printDnsRecords(domain, application.generated_hostname);
	});
}

export async function addDomain(hostname: string, options: { port?: string }) {
	const port = options.port === undefined ? undefined : Number(options.port);
	if (
		port !== undefined &&
		(!Number.isInteger(port) || port < 1 || port > 65535)
	) {
		throw new CliError("--port must be an integer between 1 and 65535.");
	}
	const { api, applicationId } = await linked();
	const [created, application] = await Promise.all([
		send<Domain>(
			api.POST("/applications/{resourceId}/domains", {
				params: { path: { resourceId: applicationId } },
				body: { hostname, ...(port !== undefined ? { port } : {}) },
			}),
		),
		send<Application>(
			api.GET("/applications/{id}", {
				params: { path: { id: applicationId } },
			}),
		),
	]);
	if (isJson()) {
		printJson(created);
		return;
	}
	console.log(`Added ${created.hostname}.`);
	printDnsRecords(created, application.generated_hostname);
	note(
		`\nRun \`fetan domains verify ${created.hostname}\` once its DNS records propagate.`,
	);
}

async function resolveDomain(
	api: Api,
	applicationId: string,
	hostname: string,
) {
	const domains = await listDomains(api, applicationId);
	const domain = domains.find((entry) => entry.hostname === hostname);
	if (!domain) throw new CliError(`${hostname} isn't on this application.`);
	return domain;
}

async function pollVerification(
	check: () => Promise<Domain>,
	deadline: number,
): Promise<Domain> {
	const result = await check();
	if (result.verification !== "pending" || Date.now() >= deadline) {
		return result;
	}
	await scheduler.wait(5000);
	return pollVerification(check, deadline);
}

export async function verifyDomain(
	hostname: string,
	options: { wait?: boolean },
) {
	const { api, applicationId } = await linked();
	const domain = await resolveDomain(api, applicationId, hostname);
	const check = () =>
		send<Domain>(
			api.POST("/applications/{resourceId}/domains/{domainId}/verify", {
				params: { path: { resourceId: applicationId, domainId: domain.id } },
			}),
		);
	const initial = await check();
	const verified =
		options.wait && initial.verification === "pending"
			? (note(`Waiting for DNS verification for ${hostname}...`),
				await pollVerification(check, Date.now() + 5 * 60_000))
			: initial;
	if (isJson()) {
		printJson(verified);
		return;
	}
	console.log(`${hostname} is ${verified.verification}.`);
	if (verified.verification === "failed") {
		throw new CliError(`Verification failed for ${hostname}.`);
	}
}

export async function setPrimaryDomain(hostname: string) {
	const { api, applicationId } = await linked();
	const domain = await resolveDomain(api, applicationId, hostname);
	const updated = await send<Domain>(
		api.POST("/applications/{resourceId}/domains/{domainId}/primary", {
			params: { path: { resourceId: applicationId, domainId: domain.id } },
		}),
	);
	if (isJson()) {
		printJson(updated);
		return;
	}
	console.log(`${updated.hostname} is now the primary domain.`);
}

export async function removeDomain(hostname: string) {
	const { api, applicationId } = await linked();
	const domain = await resolveDomain(api, applicationId, hostname);
	await confirmAction(`Remove domain ${hostname}?`);
	await send(
		api.DELETE("/applications/{resourceId}/domains/{domainId}", {
			params: { path: { resourceId: applicationId, domainId: domain.id } },
		}),
	);
	if (isJson()) {
		printJson({ removed: true, id: domain.id, hostname });
		return;
	}
	console.log(`Removed ${hostname}.`);
}
