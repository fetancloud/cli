import { spawn } from "node:child_process";
import { styleText } from "node:util";
import { autocomplete, confirm, isCancel } from "@clack/prompts";

export const SIZES = [
	"nano",
	"micro",
	"small",
	"medium",
	"large",
	"xlarge",
	"2xlarge",
] as const;

export type Size = (typeof SIZES)[number];

export type GlobalOptions = {
	json?: boolean;
	quiet?: boolean;
	team?: string;
	app?: string;
	yes?: boolean;
};

const state: { options: GlobalOptions } = { options: {} };

export function setGlobalOptions(options: GlobalOptions) {
	state.options = options;
}

export function getGlobalOptions() {
	return state.options;
}

export function isJson() {
	return Boolean(state.options.json);
}

// expected failures: the message is shown alone, without a stack.
export class CliError extends Error {}

export async function pick<T>(options: {
	message: string;
	empty: string;
	items: T[];
	label: (item: T) => string;
	nonInteractiveHint?: string;
}) {
	const [first] = options.items;
	if (!first) throw new CliError(options.empty);
	if (options.items.length === 1) return first;
	if (!process.stdin.isTTY) {
		throw new CliError(
			options.nonInteractiveHint ??
				"Multiple options found. Pass a flag to choose in non-interactive mode.",
		);
	}
	const choice = await autocomplete({
		message: options.message,
		options: options.items.map((item, index) => ({
			value: index,
			label: options.label(item),
		})),
	});
	if (isCancel(choice)) throw new CliError("Cancelled.");
	return options.items[choice]!;
}

export async function confirmAction(message: string) {
	if (state.options.yes) return;
	if (!process.stdin.isTTY) {
		throw new CliError("Pass --yes to confirm in non-interactive mode.");
	}
	const accepted = await confirm({ message });
	if (isCancel(accepted) || !accepted) throw new CliError("Cancelled.");
}

export function formatBytes(bytes: number) {
	if (bytes < 1024) return `${bytes} B`;
	if (bytes < 1_048_576) return `${(bytes / 1024).toFixed(1)} KB`;
	if (bytes < 1_073_741_824) return `${(bytes / 1_048_576).toFixed(1)} MB`;
	return `${(bytes / 1_073_741_824).toFixed(2)} GB`;
}

export function parsePositiveInt(raw: string, flag: string) {
	const value = Number(raw);
	if (!Number.isInteger(value) || value < 1) {
		throw new CliError(`${flag} must be a positive integer.`);
	}
	return value;
}

// progress goes to stderr, so stdout carries only the result.
export function note(text: string) {
	if (state.options.json || state.options.quiet) return;
	console.error(styleText("dim", text, { stream: process.stderr }));
}

export function printJson(value: unknown) {
	console.log(JSON.stringify(value, null, 2));
}

export function printTable(headers: string[], rows: string[][]) {
	if (rows.length === 0) return;
	const widths = headers.map((header, index) =>
		Math.max(header.length, ...rows.map((row) => (row[index] ?? "").length)),
	);
	const formatRow = (cells: string[]) =>
		cells
			.map((cell, index) =>
				index === cells.length - 1 ? cell : cell.padEnd(widths[index] ?? 0),
			)
			.join("  ");
	console.log(styleText("dim", formatRow(headers)));
	rows.forEach((row) => console.log(formatRow(row)));
}

export async function readStdin() {
	const chunks: Buffer[] = [];
	for await (const chunk of process.stdin) {
		chunks.push(typeof chunk === "string" ? Buffer.from(chunk) : chunk);
	}
	return Buffer.concat(chunks)
		.toString("utf8")
		.replace(/\r?\n$/, "");
}

export function openUrl(url: string) {
	const command =
		process.platform === "darwin"
			? { bin: "open", args: [url] }
			: process.platform === "win32"
				? { bin: "cmd", args: ["/c", "start", "", url] }
				: { bin: "xdg-open", args: [url] };
	const child = spawn(command.bin, command.args, {
		stdio: "ignore",
		detached: true,
	});
	child.on("error", () => {});
	child.unref();
}
