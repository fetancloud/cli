import { scheduler } from "node:timers/promises";
import { spinner } from "@clack/prompts";
import open from "open";
import { accounts, unwrap } from "#/api";
import { CliError, isJson, printJson } from "#/cli";
import { deleteToken, readStoredToken, requireToken, saveToken } from "#/store";

type DeviceCode = {
	device_code: string;
	user_code: string;
	verification_uri_complete: string;
	expires_in: number;
	interval: number;
};

const client_id = "fetan-cli";

async function approval(
	code: DeviceCode,
	interval: number,
	deadline: number,
): Promise<string> {
	if (Date.now() >= deadline) {
		throw new CliError("The code expired. Run `fetan login` again.");
	}
	await scheduler.wait(interval * 1000);
	const result = await accounts<{ access_token: string }>("/device/token", {
		body: {
			grant_type: "urn:ietf:params:oauth:grant-type:device_code",
			device_code: code.device_code,
			client_id,
		},
	});
	if (result.isOk()) return result.value.access_token;
	if (result.error.code === "authorization_pending") {
		return approval(code, interval, deadline);
	}
	if (result.error.code === "slow_down") {
		return approval(code, interval + 5, deadline);
	}
	throw new CliError(result.error.message);
}

export async function login() {
	const code = unwrap(
		await accounts<DeviceCode>("/device/code", { body: { client_id } }),
	);
	console.log(
		`Open ${code.verification_uri_complete} and confirm the code ${code.user_code}.`,
	);
	await open(code.verification_uri_complete);
	const progress = spinner();
	progress.start("Waiting for approval");
	// the spinner's timer keeps the process alive until it is cleared, even after an error.
	const token = await approval(
		code,
		code.interval,
		Date.now() + code.expires_in * 1000,
	).finally(() => progress.clear());
	await saveToken(token);
	console.log("Signed in.");
}

export async function logout() {
	const token = await readStoredToken();
	// forget the token even when revoking it fails, so a dead session can't block sign-out.
	await deleteToken();
	if (token) unwrap(await accounts("/sign-out", { token, body: {} }));
	console.log("Signed out.");
}

export async function whoami() {
	const session = unwrap(
		await accounts<{
			user: { id: string; name: string; email: string };
		} | null>("/get-session", {
			token: await requireToken(),
		}),
	);
	if (!session) throw new CliError("Your session expired. Run `fetan login`.");
	if (isJson()) {
		printJson(session.user);
		return;
	}
	console.log(session.user.email);
}
