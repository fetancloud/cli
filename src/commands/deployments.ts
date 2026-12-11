import { type Deployment, linked, type Page, send } from "#/api";
import { confirmAction, isJson, note, printJson, printTable } from "#/cli";

type DeploymentListItem = Deployment & {
	trigger: string;
	commit_sha: string | null;
	commit_branch: string | null;
	created_at: string;
};

export async function listDeployments(options: {
	limit?: string;
	status?: Deployment["status"];
	branch?: string;
}) {
	const { api, applicationId } = await linked();
	const limit = options.limit ? Number(options.limit) : 20;
	const page = await send<Page<DeploymentListItem>>(
		api.GET("/applications/{resourceId}/deployments", {
			params: {
				path: { resourceId: applicationId },
				query: {
					limit,
					status: options.status,
					branch: options.branch,
				},
			},
		}),
	);
	if (isJson()) {
		printJson(page.items);
		return;
	}
	if (page.items.length === 0) {
		note("No deployments yet. Run `fetan deploy`.");
		return;
	}
	printTable(
		["ID", "STATUS", "TRIGGER", "BRANCH", "COMMIT", "CREATED"],
		page.items.map((item) => [
			item.id,
			item.status,
			item.trigger,
			item.commit_branch ?? "-",
			item.commit_sha ? item.commit_sha.slice(0, 7) : "-",
			item.created_at,
		]),
	);
}

export async function getDeployment(deploymentId: string) {
	const { api } = await linked();
	const deployment = await send<
		DeploymentListItem & {
			url: string | null;
			finished_at?: string | null;
		}
	>(
		api.GET("/deployments/{deploymentId}", {
			params: { path: { deploymentId } },
		}),
	);
	if (isJson()) {
		printJson(deployment);
		return;
	}
	printTable(
		["FIELD", "VALUE"],
		[
			["id", deployment.id],
			["status", deployment.status],
			["trigger", deployment.trigger],
			["branch", deployment.commit_branch ?? "-"],
			["commit", deployment.commit_sha ?? "-"],
			["url", deployment.url ?? "-"],
			["build", deployment.build?.id ?? "-"],
			["error", deployment.error ?? "-"],
			["created", deployment.created_at],
		],
	);
}

export async function rollbackDeployment(deploymentId: string) {
	const { api } = await linked();
	await confirmAction(`Roll back to deployment ${deploymentId}?`);
	const result = await send<Deployment>(
		api.POST("/deployments/{deploymentId}/rollback", {
			params: { path: { deploymentId } },
		}),
	);
	if (isJson()) {
		printJson(result);
		return;
	}
	console.log(`Rolled back (deployment ${result.id}).`);
}

export async function cancelDeployment(deploymentId: string) {
	const { api } = await linked();
	const result = await send<{ status: string }>(
		api.POST("/deployments/{deploymentId}/cancel", {
			params: { path: { deploymentId } },
		}),
	);
	if (isJson()) {
		printJson(result);
		return;
	}
	console.log(`Deployment ${deploymentId} canceled.`);
}
