import { deepEqual } from "node:assert/strict";
import { test } from "node:test";
import { hoistGlobalFlags } from "./argv";

test("hoists trailing global flags before subcommands", () => {
	deepEqual(hoistGlobalFlags(["node", "fetan", "init", "-y"]), [
		"node",
		"fetan",
		"-y",
		"init",
	]);
	deepEqual(hoistGlobalFlags(["node", "fetan", "whoami", "--json"]), [
		"node",
		"fetan",
		"--json",
		"whoami",
	]);
	deepEqual(
		hoistGlobalFlags([
			"node",
			"fetan",
			"apps",
			"status",
			"--app",
			"app_1",
			"--team=team_1",
			"-q",
		]),
		[
			"node",
			"fetan",
			"--app",
			"app_1",
			"--team=team_1",
			"-q",
			"apps",
			"status",
		],
	);
});

test("leaves pass-through arguments after -- and run <cmd> untouched", () => {
	deepEqual(
		hoistGlobalFlags([
			"node",
			"fetan",
			"ssh",
			"my-app",
			"--",
			"sh",
			"-c",
			"echo -y",
		]),
		["node", "fetan", "ssh", "my-app", "--", "sh", "-c", "echo -y"],
	);
	deepEqual(hoistGlobalFlags(["node", "fetan", "run", "npm", "init", "-y"]), [
		"node",
		"fetan",
		"run",
		"npm",
		"init",
		"-y",
	]);
});

test("preserves boolean --team on env subcommands while hoisting other global flags", () => {
	deepEqual(
		hoistGlobalFlags(["node", "fetan", "env", "ls", "--team", "--json"]),
		["node", "fetan", "--json", "env", "ls", "--team"],
	);
});
