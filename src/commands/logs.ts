import { scheduler } from "node:timers/promises";
import { type Api, linked, send } from "#/api";
import { CliError } from "#/cli";

type LogPage = {
	entries: { timestamp: string; line: string }[];
	nextCursor: string | null;
};

const units = { s: 1000, m: 60_000, h: 3_600_000, d: 86_400_000 };

function parseSince(value: string) {
	const match = /^(\d+)([smhd])$/.exec(value);
	const date = match
		? new Date(
				Date.now() - Number(match[1]) * units[match[2] as keyof typeof units],
			)
		: new Date(value);
	if (Number.isNaN(date.getTime())) {
		throw new CliError(`--since takes 30m, 2h or an ISO time, not ${value}.`);
	}
	return date.toISOString();
}

// prints every line after the cursor and returns the cursor to continue from.
export async function drain(
	api: Api,
	id: string,
	cursor: string | undefined,
	build?: { source: "build"; buildId: string },
): Promise<string | undefined> {
	const page = await send<LogPage>(
		api.GET("/applications/{id}/logs", {
			params: {
				path: { id },
				query: { ...build, order: "forward", limit: 1000, cursor },
			},
		}),
	);
	page.entries.forEach((entry) => console.log(entry.line));
	return page.nextCursor
		? drain(api, id, page.nextCursor, build)
		: (page.entries.at(-1)?.timestamp ?? cursor);
}

export async function logs(options: { since?: string; follow?: boolean }) {
	const { api, applicationId } = await linked();
	const recent = await send<LogPage>(
		api.GET("/applications/{id}/logs", {
			params: {
				path: { id: applicationId },
				query: {
					order: "backward",
					limit: 200,
					since: options.since && parseSince(options.since),
				},
			},
		}),
	);
	const entries = recent.entries.reverse();
	entries.forEach((entry) => console.log(entry.line));
	if (!options.follow) return;
	let cursor = entries.at(-1)?.timestamp;
	for (;;) {
		await scheduler.wait(2000);
		cursor = await drain(api, applicationId, cursor);
	}
}
