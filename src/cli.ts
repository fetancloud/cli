import { styleText } from "node:util";
import { autocomplete, isCancel } from "@clack/prompts";

// expected failures: the message is shown alone, without a stack
export class CliError extends Error {}

export async function pick<T>(options: {
	message: string;
	empty: string;
	items: T[];
	label: (item: T) => string;
}) {
	const [first] = options.items;
	if (!first) throw new CliError(options.empty);
	if (options.items.length === 1) return first;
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

// progress goes to stderr, so stdout carries only the result.
export function note(text: string) {
	console.error(styleText("dim", text, { stream: process.stderr }));
}
