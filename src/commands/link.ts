import { type Application, createApi, pickTeam, send } from "#/api";
import { CliError, getGlobalOptions, isJson, pick, printJson } from "#/cli";
import { createApp, type CreateAppOptions, listAllApps } from "#/commands/apps";
import { deleteProject, requireToken, writeProject } from "#/store";

export async function link(options: { team?: string; app?: string } = {}) {
	const token = await requireToken();
	const globals = getGlobalOptions();
	const teamId =
		options.team ??
		globals.team ??
		process.env.FETAN_TEAM_ID ??
		(await pickTeam(token)).id;
	const api = createApi(token, teamId);
	const applications = await listAllApps(api);
	const targetApp = options.app ?? globals.app ?? process.env.FETAN_APP_ID;
	const application: Application = targetApp
		? (() => {
				const found = applications.find(
					(entry) => entry.id === targetApp || entry.name === targetApp,
				);
				if (!found) {
					throw new CliError(`Application ${targetApp} was not found.`);
				}
				return found;
			})()
		: await pick({
				message: "Choose an application",
				empty: "This team has no applications yet.",
				nonInteractiveHint:
					"Multiple applications found. Pass --app <id|name>.",
				items: applications,
				label: (entry) => entry.name,
			});
	await writeProject({ teamId, applicationId: application.id });
	if (isJson()) {
		printJson({
			teamId,
			applicationId: application.id,
			name: application.name,
		});
		return;
	}
	console.log(`Linked this directory to ${application.name}.`);
}

export async function unlink() {
	const removed = await deleteProject();
	if (!removed) {
		throw new CliError("This directory isn't linked to an application.");
	}
	if (isJson()) {
		printJson({ unlinked: true });
		return;
	}
	console.log("Unlinked this directory.");
}

export async function init(options: CreateAppOptions) {
	const created = await createApp(options);
	await writeProject({ teamId: created.teamId, applicationId: created.id });
	if (isJson()) {
		printJson({
			teamId: created.teamId,
			applicationId: created.id,
			name: created.name,
		});
		return;
	}
	const application = await send<Application>(
		created.api.GET("/applications/{id}", {
			params: { path: { id: created.id } },
		}),
	);
	const hostname =
		application.primary_hostname ?? application.generated_hostname;
	console.log(
		`Created and linked ${created.name} (${created.id})${hostname ? ` -> https://${hostname}` : ""}.`,
	);
}
