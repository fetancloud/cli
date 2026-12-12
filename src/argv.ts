const GLOBAL_BOOL_FLAGS = new Set(["--json", "-q", "--quiet", "-y", "--yes"]);
const GLOBAL_VALUE_FLAGS = new Set(["--team", "--app"]);

// Moves global flags placed after a subcommand (e.g. `fetan init -y`, `fetan whoami --json`)
// before the subcommand so Commander's `enablePositionalOptions()` accepts them everywhere,
// while leaving pass-through command arguments (`run <cmd...>`, `-- <cmd...>`) and `env --team` untouched.
export function hoistGlobalFlags(argv: string[]): string[] {
	if (argv.length <= 2) return argv;
	const prefix = argv.slice(0, 2);
	const args = argv.slice(2);

	const hoisted: string[] = [];
	const rest: string[] = [];

	let firstCommand: string | null = null;
	let stopHoisting = false;

	for (let i = 0; i < args.length; i += 1) {
		const token = args[i] as string;
		if (stopHoisting) {
			rest.push(token);
			continue;
		}
		if (token === "--") {
			stopHoisting = true;
			rest.push(token);
			continue;
		}

		// Track the first non-option token to detect `run` (pass-through) and `env` (`--team` boolean flag).
		if (!token.startsWith("-")) {
			if (firstCommand === null) {
				firstCommand = token;
			} else if (firstCommand === "run") {
				// Everything starting at the command argument of `run <command...>` belongs to the child command.
				stopHoisting = true;
			}
			rest.push(token);
			continue;
		}

		if (GLOBAL_BOOL_FLAGS.has(token)) {
			hoisted.push(token);
			continue;
		}

		const eqIndex = token.indexOf("=");
		const flagName = eqIndex === -1 ? token : token.slice(0, eqIndex);
		if (GLOBAL_VALUE_FLAGS.has(flagName)) {
			// `fetan env ... --team` is a boolean flag meaning team-level variables, not `--team <id>`.
			if (flagName === "--team" && firstCommand === "env" && eqIndex === -1) {
				const next = args[i + 1];
				if (next === undefined || next.startsWith("-")) {
					rest.push(token);
					continue;
				}
			}
			if (eqIndex !== -1) {
				hoisted.push(token);
				continue;
			}
			const next = args[i + 1];
			if (next !== undefined && !next.startsWith("-")) {
				hoisted.push(token, next);
				i += 1;
				continue;
			}
		}

		rest.push(token);
	}

	return [...prefix, ...hoisted, ...rest];
}
