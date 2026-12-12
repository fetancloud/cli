import { type Application, resolveApp, send } from "#/api";
import { CliError, note, pick } from "#/cli";
import { streamSse } from "#/sse";

type TerminalEvent = {
	ready?: boolean;
	sessionId?: string;
	output?: string;
};

export async function ssh(
	args: string[] = [],
	options: { workload?: string } = {},
) {
	// If the user invoked `fetan ssh -- <cmd...>` or `fetan ssh <app> -- <cmd...>`,
	// Commander strips `--` from args; detect explicit `--` in process.argv so `fetan ssh -- env`
	// does not mistake `env` for an app name.
	const dashIndex = process.argv.indexOf("--");
	const commandFromDash =
		dashIndex !== -1 ? process.argv.slice(dashIndex + 1) : [];
	const beforeDash =
		dashIndex !== -1
			? args.slice(0, Math.max(0, args.length - commandFromDash.length))
			: args;
	const appArg = beforeDash[0];
	const command =
		commandFromDash.length > 0 ? commandFromDash : beforeDash.slice(1);

	const { api, token, teamId, applicationId } = await resolveApp(appArg);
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
		: application.workloads.length > 1 &&
			  process.stdin.isTTY &&
			  command.length === 0
			? await pick({
					message: "Choose a workload",
					empty: "No workloads found on this application.",
					nonInteractiveHint: "Multiple workloads found. Pass --workload <id>.",
					items: application.workloads,
					label: (entry) => `${entry.name} (${entry.id})`,
				})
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

	const interactive = command.length === 0;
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
					...(command.length > 0 ? { command } : {}),
				},
				signal: abort.signal,
			},
		)) {
			if (event.ready && event.sessionId && !session.attached && interactive) {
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
