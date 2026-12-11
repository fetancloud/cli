import open from "open";
import { type Application, linked, send } from "#/api";
import { CliError } from "#/cli";

export async function openApplication() {
	const { api, applicationId } = await linked();
	const application = await send<Application>(
		api.GET("/applications/{id}", { params: { path: { id: applicationId } } }),
	);
	const hostname =
		application.primary_hostname ?? application.generated_hostname;
	if (!hostname) throw new CliError(`${application.name} has no URL.`);
	console.log(`https://${hostname}`);
	await open(`https://${hostname}`);
}
