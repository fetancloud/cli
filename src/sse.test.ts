import { deepEqual, rejects } from "node:assert/strict";
import { test } from "node:test";
import { CliError } from "./cli";
import { parseSse } from "./sse";

function streamOf(chunks: string[]) {
	const encoder = new TextEncoder();
	return new ReadableStream<Uint8Array>({
		start(controller) {
			chunks.forEach((chunk) => controller.enqueue(encoder.encode(chunk)));
			controller.close();
		},
	});
}

test("parses chunked SSE messages and ignores keepalive pings", async () => {
	const stream = streamOf([
		'event: ping\ndata: \n\nevent: message\ndata: {"n":',
		'1}\n\nevent: message\ndata: {"n":2}\n\n',
	]);
	const items: { n: number }[] = [];
	for await (const item of parseSse<{ n: number }>(stream)) {
		items.push(item);
	}
	deepEqual(items, [{ n: 1 }, { n: 2 }]);
});

test("throws CliError on SSE error event", async () => {
	const stream = streamOf([
		'event: message\ndata: {"ok":true}\n\nevent: error\ndata: {"message":"No shell."}\n\n',
	]);
	const items: unknown[] = [];
	await rejects(
		async () => {
			for await (const item of parseSse(stream)) {
				items.push(item);
			}
		},
		(error: unknown) =>
			error instanceof CliError && error.message === "No shell.",
	);
	deepEqual(items, [{ ok: true }]);
});
