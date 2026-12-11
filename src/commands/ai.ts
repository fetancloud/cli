import { listAllPages, type Page, send, teamContext } from "#/api";
import {
	CliError,
	confirmAction,
	isJson,
	note,
	printJson,
	printTable,
} from "#/cli";

type AiModel = {
	id: string;
	provider: string;
	author: string;
	name: string;
	description: string;
	context_length: number;
	max_output_tokens: number | null;
	input_modalities: string[];
	output_modalities: string[];
	input_price_santim: number;
	output_price_santim: number;
	cache_read_price_santim: number | null;
	cache_write_price_santim: number | null;
	supports_tools: boolean;
	supports_reasoning: boolean;
	supports_structured_outputs: boolean;
	released_at: string;
	retired_at: string | null;
};

type AiKey = {
	id: string;
	name: string;
	prefix: string;
	last4: string;
	monthly_budget_santim: number | null;
	expires_at: string | null;
	revoked_at: string | null;
	last_used_at: string | null;
	created_at?: string;
	month_to_date_spend_santim?: number;
	spend_santim?: number;
};

type CreatedAiKey = {
	id: string;
	name: string;
	prefix: string;
	last4: string;
	secret: string;
	monthly_budget_santim: number | null;
	expires_at: string | null;
	created_at: string;
};

type AiLog = {
	id: string;
	team_id: string;
	key_id: string | null;
	source: string;
	model: string;
	status: "success" | "error";
	http_status: number;
	error: string | null;
	input_tokens: number;
	output_tokens: number;
	cached_tokens: number;
	reasoning_tokens: number;
	latency_ms: number;
	ttft_ms: number | null;
	cost_santim: number;
	created_at: string;
	request_body?: unknown;
	response_body?: unknown;
};

const CAPABILITIES = [
	"tools",
	"reasoning",
	"structured_outputs",
	"vision",
] as const;

const LOG_STATUSES = ["success", "error"] as const;

function formatSantim(value: number | null | undefined) {
	if (value === null || value === undefined) return "-";
	return `${Number.isInteger(value) ? value : value.toFixed(2)} santim`;
}

export async function listAiModels(options: {
	search?: string;
	author?: string;
	capability?: "tools" | "reasoning" | "structured_outputs" | "vision";
}) {
	if (
		options.capability !== undefined &&
		!CAPABILITIES.includes(options.capability)
	) {
		throw new CliError(
			`--capability must be one of: ${CAPABILITIES.join(", ")}.`,
		);
	}
	const { api } = await teamContext();
	const items = await listAllPages((cursor) =>
		send<Page<AiModel>>(
			api.GET("/ai/models", {
				params: {
					query: {
						cursor,
						limit: 100,
						search: options.search,
						author: options.author,
						capability: options.capability,
					},
				},
			}),
		),
	);
	if (isJson()) {
		printJson(items);
		return;
	}
	if (items.length === 0) {
		note("No AI models matched.");
		return;
	}
	printTable(
		["ID", "NAME", "AUTHOR", "CONTEXT", "INPUT/1M", "OUTPUT/1M"],
		items.map((model) => [
			model.id,
			model.name,
			model.author,
			model.context_length !== undefined ? String(model.context_length) : "-",
			formatSantim(model.input_price_santim),
			formatSantim(model.output_price_santim),
		]),
	);
}

export async function getAiModel(id: string) {
	const { api } = await teamContext();
	const model = await send<AiModel>(
		api.GET("/ai/model", {
			params: { query: { id } },
		}),
	);
	if (isJson()) {
		printJson(model);
		return;
	}
	const capabilities = [
		model.supports_tools ? "tools" : null,
		model.supports_reasoning ? "reasoning" : null,
		model.supports_structured_outputs ? "structured_outputs" : null,
		model.input_modalities.includes("image") ? "vision" : null,
	].filter((entry): entry is string => entry !== null);
	printTable(
		["FIELD", "VALUE"],
		[
			["id", model.id],
			["name", model.name],
			["author", model.author],
			["provider", model.provider],
			["context_length", String(model.context_length)],
			[
				"max_output_tokens",
				model.max_output_tokens !== null
					? String(model.max_output_tokens)
					: "-",
			],
			["input_price_santim", formatSantim(model.input_price_santim)],
			["output_price_santim", formatSantim(model.output_price_santim)],
			["capabilities", capabilities.length > 0 ? capabilities.join(", ") : "-"],
			["released_at", model.released_at],
			...(model.description ? [["description", model.description]] : []),
		],
	);
}

export async function listAiKeys() {
	const { api } = await teamContext();
	const keys = await send<AiKey[]>(api.GET("/ai/keys"));
	if (isJson()) {
		printJson(keys);
		return;
	}
	if (keys.length === 0) {
		note("No AI keys yet. Create one with `fetan ai keys create`.");
		return;
	}
	printTable(
		["ID", "NAME", "KEY", "BUDGET", "SPEND", "STATUS", "EXPIRES", "LAST USED"],
		keys.map((key) => [
			key.id,
			key.name,
			`${key.prefix}...${key.last4}`,
			formatSantim(key.monthly_budget_santim),
			formatSantim(key.month_to_date_spend_santim ?? key.spend_santim),
			key.revoked_at ? "revoked" : "active",
			key.expires_at ?? "-",
			key.last_used_at ?? "-",
		]),
	);
}

export async function createAiKey(options: {
	name: string;
	budgetSantim?: string;
	expires?: string;
}) {
	const monthlyBudgetSantim =
		options.budgetSantim === undefined
			? undefined
			: Number(options.budgetSantim);
	if (
		monthlyBudgetSantim !== undefined &&
		(!Number.isInteger(monthlyBudgetSantim) || monthlyBudgetSantim < 0)
	) {
		throw new CliError("--budget-santim must be a non-negative integer.");
	}
	const expiresDate =
		options.expires === undefined ? undefined : new Date(options.expires);
	if (expiresDate !== undefined && Number.isNaN(expiresDate.getTime())) {
		throw new CliError("--expires must be a valid ISO date or timestamp.");
	}
	const { api } = await teamContext();
	const created = await send<CreatedAiKey>(
		api.POST("/ai/keys", {
			body: {
				name: options.name,
				...(monthlyBudgetSantim !== undefined ? { monthlyBudgetSantim } : {}),
				...(expiresDate !== undefined
					? { expiresAt: expiresDate.toISOString() }
					: {}),
			},
		}),
	);
	if (isJson()) {
		printJson(created);
		return;
	}
	console.log(`Created AI key ${created.name} (${created.id}).`);
	console.log(`Secret: ${created.secret}`);
	note("Save this secret now — it won't be shown again.");
}

export async function revokeAiKey(id: string) {
	const { api } = await teamContext();
	await confirmAction(`Revoke AI key ${id}?`);
	const result = await send<{ id: string }>(
		api.DELETE("/ai/keys/{id}", {
			params: { path: { id } },
		}),
	);
	if (isJson()) {
		printJson({ revoked: true, id: result.id });
		return;
	}
	console.log(`Revoked AI key ${result.id}.`);
}

export async function listAiLogs(options: {
	keyId?: string;
	model?: string;
	status?: "success" | "error";
	limit?: string;
}) {
	if (options.status !== undefined && !LOG_STATUSES.includes(options.status)) {
		throw new CliError(`--status must be one of: ${LOG_STATUSES.join(", ")}.`);
	}
	const limit = options.limit ? Number(options.limit) : 20;
	if (!Number.isInteger(limit) || limit < 1 || limit > 100) {
		throw new CliError("--limit must be an integer between 1 and 100.");
	}
	const { api } = await teamContext();
	const page = await send<Page<AiLog>>(
		api.GET("/ai/logs", {
			params: {
				query: {
					limit,
					keyId: options.keyId,
					model: options.model,
					status: options.status,
				},
			},
		}),
	);
	if (isJson()) {
		printJson(page.items);
		return;
	}
	if (page.items.length === 0) {
		note("No AI request logs yet.");
		return;
	}
	printTable(
		["ID", "MODEL", "STATUS", "HTTP", "TOKENS", "COST", "LATENCY", "CREATED"],
		page.items.map((entry) => [
			entry.id,
			entry.model,
			entry.status,
			String(entry.http_status),
			`${entry.input_tokens}/${entry.output_tokens}`,
			formatSantim(entry.cost_santim),
			`${entry.latency_ms}ms`,
			entry.created_at,
		]),
	);
}

export async function getAiLog(id: string) {
	const { api } = await teamContext();
	const entry = await send<AiLog>(
		api.GET("/ai/logs/{id}", {
			params: { path: { id } },
		}),
	);
	if (isJson()) {
		printJson(entry);
		return;
	}
	printTable(
		["FIELD", "VALUE"],
		[
			["id", entry.id],
			["model", entry.model],
			["source", entry.source],
			["status", entry.status],
			["http_status", String(entry.http_status)],
			["key_id", entry.key_id ?? "-"],
			["input_tokens", String(entry.input_tokens)],
			["output_tokens", String(entry.output_tokens)],
			["cached_tokens", String(entry.cached_tokens)],
			["reasoning_tokens", String(entry.reasoning_tokens)],
			["cost_santim", formatSantim(entry.cost_santim)],
			["latency_ms", `${entry.latency_ms}ms`],
			["ttft_ms", entry.ttft_ms !== null ? `${entry.ttft_ms}ms` : "-"],
			["error", entry.error ?? "-"],
			["created_at", entry.created_at],
		],
	);
	if (entry.request_body !== undefined && entry.request_body !== null) {
		console.log("\nRequest body:");
		printJson(entry.request_body);
	}
	if (entry.response_body !== undefined && entry.response_body !== null) {
		console.log("\nResponse body:");
		printJson(entry.response_body);
	}
}
