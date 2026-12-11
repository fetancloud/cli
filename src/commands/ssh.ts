import { type Application, linked, send } from "#/api";
import { CliError, note } from "#/cli";
import { streamSse } from "#/sse";

type TerminalEvent = {
	ready?: boolean;
	sessionId?: string;
	output?: string;
};

export async function ssh(options: { workload?: string } = {}) {
	const { api, token, teamId, applicationId } = await linked();
	const application = await send<Application>(
		api.GET("/applications/{id}", {
			params: { path: { id: applicationId } },
		}),
	);
	const workload = options.workload
		? application.workloads.find(
				(entry) =>
					entry.id === options.workload || entry.name === options.workload,
			)
		: application.workloads[0];
	if (!workload) {
		throw new CliError(
			options.workload
				? `Workload ${options.workload} was not found on this application.`
				: "No workloads found on this application.",
		);
	}

	const workloadId = workload.id;
	const abort = new AbortController();
	const session: {
		id: string | undefined;
		seq: number;
		pendingInput: Promise<void>;
		rawEnabled: boolean;
		attached: boolean;
		error: unknown;
	} = {
		id: undefined,
		seq: 0,
		pendingInput: Promise.resolve(),
		rawEnabled: false,
		attached: false,
		error: undefined,
	};

	const onData = (chunk: Buffer | string) => {
		const sessionId = session.id;
		if (!sessionId) return;
		const seq = (session.seq += 1);
		const data = (
			typeof chunk === "string" ? Buffer.from(chunk) : chunk
		).toString("base64");
		session.pendingInput = session.pendingInput
			.then(() =>
				send(
					api.POST("/applications/{id}/terminal/input", {
						params: { path: { id: applicationId } },
						body: { workloadId, sessionId, seq, data },
						signal: abort.signal,
					}),
				),
			)
			.then(() => undefined)
			.catch((error: unknown) => {
				if (abort.signal.aborted) return;
				session.error = error;
				note(error instanceof Error ? error.message : "Failed to send input.");
				abort.abort();
			});
	};

	const onResize = () => {
		const sessionId = session.id;
		if (!sessionId) return;
		send(
			api.POST("/applications/{id}/terminal/resize", {
				params: { path: { id: applicationId } },
				body: {
					workloadId,
					sessionId,
					cols: process.stdout.columns || 80,
					rows: process.stdout.rows || 24,
				},
				signal: abort.signal,
			}),
		).catch(() => {});
	};

	const onSignal = () => {
		abort.abort();
	};

	process.on("SIGINT", onSignal);
	process.on("SIGTERM", onSignal);

	try {
		for await (const event of streamSse<TerminalEvent>(
			`/applications/${applicationId}/terminal`,
			{
				token,
				teamId,
				query: {
					workloadId,
					cols: process.stdout.columns || 80,
					rows: process.stdout.rows || 24,
				},
				signal: abort.signal,
			},
		)) {
			if (event.ready && event.sessionId && !session.attached) {
				session.id = event.sessionId;
				session.attached = true;
				if (process.stdin.isTTY) {
					process.stdin.setRawMode(true);
					session.rawEnabled = true;
				}
				process.stdin.on("data", onData);
				process.stdout.on("resize", onResize);
				process.stdin.resume();
			}
			if (event.output) {
				process.stdout.write(Buffer.from(event.output, "base64"));
			}
		}
	} catch (error) {
		if (session.error !== undefined) throw session.error;
		if (!abort.signal.aborted) throw error;
	} finally {
		abort.abort();
		process.off("SIGINT", onSignal);
		process.off("SIGTERM", onSignal);
		process.stdout.off("resize", onResize);
		process.stdin.off("data", onData);
		if (session.rawEnabled && process.stdin.isTTY) {
			process.stdin.setRawMode(false);
		}
		process.stdin.pause();
	}
}
