import { type Application, linked, send } from "#/api";
import { CliError, isJson, openUrl, printJson } from "#/cli";

export async function openApplication() {
	const { api, applicationId } = await linked();
	const application = await send<Application>(
		api.GET("/applications/{id}", { params: { path: { id: applicationId } } }),
	);
	const hostname =
		application.primary_hostname ?? application.generated_hostname;
	if (!hostname) throw new CliError(`${application.name} has no URL.`);
	const url = `https://${hostname}`;
	if (isJson()) {
		printJson({ url });
		openUrl(url);
		return;
	}
	console.log(url);
	openUrl(url);
}
