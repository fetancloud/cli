import { Result } from "neverthrow";
import { apiUrl, failureMessage } from "./api";
import { CliError } from "./cli";

export async function* parseSse<T>(
	body: ReadableStream<Uint8Array>,
): AsyncGenerator<T> {
	const reader = body.getReader();
	const decoder = new TextDecoder();
	let buffer = "";
	try {
		for (;;) {
			const { value, done } = await reader.read();
			if (done) break;
			buffer += decoder.decode(value, { stream: true }).replace(/\r\n/g, "\n");
			for (;;) {
				const boundary = buffer.indexOf("\n\n");
				if (boundary === -1) break;
				const raw = buffer.slice(0, boundary);
				buffer = buffer.slice(boundary + 2);
				const parsed = parseFrame(raw);
				if (!parsed || parsed.event === "ping") continue;
				if (parsed.event === "error") {
					const message = Result.fromThrowable(
						() => JSON.parse(parsed.data) as { message?: string },
					)()
						.map((payload) => payload.message)
						.unwrapOr(undefined);
					throw new CliError(message ?? "Stream failed.");
				}
				if (parsed.data) yield JSON.parse(parsed.data) as T;
			}
		}
	} finally {
		await reader.cancel().catch(() => {});
	}
}

function parseFrame(raw: string) {
	const lines = raw.split("\n");
	let event = "message";
	const dataLines: string[] = [];
	lines.forEach((line) => {
		if (!line || line.startsWith(":")) return;
		if (line.startsWith("event:")) {
			event = line.slice(6).trim();
			return;
		}
		if (line.startsWith("data:")) {
			dataLines.push(line.slice(5).trimStart());
		}
	});
	if (dataLines.length === 0 && event === "message") return null;
	return { event, data: dataLines.join("\n") };
}

export async function* streamSse<T>(
	path: string,
	options: {
		token: string;
		teamId?: string;
		query?: Record<string, string | string[] | number | boolean | undefined>;
		signal?: AbortSignal;
	},
): AsyncGenerator<T> {
	const url = new URL(`${apiUrl}/v1${path}`);
	if (options.query) {
		Object.entries(options.query).forEach(([key, value]) => {
			if (value === undefined) return;
			if (Array.isArray(value)) {
				value.forEach((item) => url.searchParams.append(key, item));
				return;
			}
			url.searchParams.set(key, String(value));
		});
	}
	const response = await fetch(url, {
		headers: {
			accept: "text/event-stream",
			authorization: `Bearer ${options.token}`,
			...(options.teamId && { "fetan-team": options.teamId }),
		},
		signal: options.signal,
	});
	if (!response.ok) {
		const body = await response.json().catch(() => null);
		throw new CliError(failureMessage(body, response.status).message);
	}
	if (!response.body) throw new CliError("Empty event stream.");
	yield* parseSse<T>(response.body);
}
