import { type Application, createApi, type Page, send } from "#/api";
import { pick } from "#/cli";
import { requireToken, writeProject } from "#/store";

type Organization = { name: string; teams: { id: string; name: string }[] };

export async function link() {
	const token = await requireToken();
	const organizations = await send<Organization[]>(
		createApi(token).GET("/organizations"),
	);
	const team = await pick({
		message: "Choose a team",
		empty: "You aren't in a team yet.",
		items: organizations.flatMap((organization) =>
			organization.teams.map((team) => ({
				...team,
				label: `${organization.name} / ${team.name}`,
			})),
		),
		label: (team) => team.label,
	});
	// the first 100 cover a team today; past that, link needs a server-side search.
	const applications = await send<Page<Application>>(
		createApi(token, team.id).GET("/applications", {
			params: { query: { limit: 100 } },
		}),
	);
	const application = await pick({
		message: "Choose an application",
		empty: `${team.name} has no applications yet.`,
		items: applications.items,
		label: (application) => application.name,
	});
	await writeProject({ teamId: team.id, applicationId: application.id });
	console.log(`Linked this directory to ${application.name}.`);
}
