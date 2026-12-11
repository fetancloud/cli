import { linked, send } from "#/api";
import { CliError } from "#/cli";

type Variable = { key: string; value: string | null; sensitive: boolean };

export async function listVariables() {
	const { api, applicationId } = await linked();
	const variables = await send<Variable[]>(
		api.GET("/applications/{resourceId}/variables", {
			params: { path: { resourceId: applicationId } },
		}),
	);
	variables.forEach((variable) =>
		console.log(
			`${variable.key}=${variable.sensitive ? "<hidden>" : (variable.value ?? "")}`,
		),
	);
}

export async function setVariable(assignment: string, sensitive = false) {
	const separator = assignment.indexOf("=");
	if (separator < 1) throw new CliError("Pass the variable as KEY=VALUE.");
	const key = assignment.slice(0, separator);
	const { api, applicationId } = await linked();
	await send(
		api.POST("/variables", {
			body: {
				key,
				value: assignment.slice(separator + 1),
				sensitive,
				resourceId: applicationId,
			},
		}),
	);
	console.log(`Set ${key}.`);
}
