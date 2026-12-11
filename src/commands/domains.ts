import { type Api, linked, send } from "#/api";
import { CliError, note } from "#/cli";

type Domain = {
	id: string;
	hostname: string;
	verification: "pending" | "verified" | "failed";
	certificate: "pending" | "issued" | "failed" | null;
};

const listDomains = (api: Api, resourceId: string) =>
	send<Domain[]>(
		api.GET("/applications/{resourceId}/domains", {
			params: { path: { resourceId } },
		}),
	);

export async function showDomains() {
	const { api, applicationId } = await linked();
	const domains = await listDomains(api, applicationId);
	if (domains.length === 0)
		note("No domains yet. Add one with `fetan domains add <hostname>`.");
	domains.forEach((domain) =>
		console.log(
			[
				domain.hostname,
				domain.verification,
				domain.certificate && `certificate ${domain.certificate}`,
			]
				.filter(Boolean)
				.join("  "),
		),
	);
}

export async function addDomain(hostname: string) {
	const { api, applicationId } = await linked();
	await send(
		api.POST("/applications/{resourceId}/domains", {
			params: { path: { resourceId: applicationId } },
			body: { hostname },
		}),
	);
	console.log(
		`Added ${hostname}. Run \`fetan domains verify ${hostname}\` once its DNS points here.`,
	);
}

export async function verifyDomain(hostname: string) {
	const { api, applicationId } = await linked();
	const domains = await listDomains(api, applicationId);
	const domain = domains.find((entry) => entry.hostname === hostname);
	if (!domain) throw new CliError(`${hostname} isn't on this application.`);
	const verified = await send<Domain>(
		api.POST("/applications/{resourceId}/domains/{domainId}/verify", {
			params: { path: { resourceId: applicationId, domainId: domain.id } },
		}),
	);
	console.log(`${hostname} is ${verified.verification}.`);
}
