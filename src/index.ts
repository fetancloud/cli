import { styleText } from "node:util";
import { Command } from "commander";
import { CliError, type GlobalOptions, setGlobalOptions } from "#/cli";
import { login, logout, whoami } from "#/commands/account";
import { deploy } from "#/commands/deploy";
import { addDomain, showDomains, verifyDomain } from "#/commands/domains";
import { listVariables, setVariable } from "#/commands/env";
import { link } from "#/commands/link";
import { logs } from "#/commands/logs";
import { openApplication } from "#/commands/open";
import { version } from "#/package.json";

const program = new Command("fetan")
	.description("Deploy and manage Fetan applications.")
	.version(version)
	.option("--json", "output JSON")
	.option("-q, --quiet", "suppress progress output")
	.option("--team <id>", "override the team id")
	.option("--app <id>", "override the application id")
	.option("-y, --yes", "skip confirmation prompts")
	.hook("preAction", (command) => {
		setGlobalOptions(command.optsWithGlobals<GlobalOptions>());
	});

program.command("login").description("Sign in.").action(login);
program.command("logout").description("Sign out.").action(logout);
program
	.command("whoami")
	.description("Show who you're signed in as.")
	.action(whoami);
program
	.command("link")
	.description("Link this directory to an application.")
	.action(link);
program
	.command("deploy")
	.description("Deploy this directory and stream the build.")
	.action(deploy);
program
	.command("logs")
	.description("Show the application's logs.")
	.option("--since <time>", "start at 30m, 2h or an ISO time ago")
	.option("-f, --follow", "keep printing new logs")
	.action(logs);
program
	.command("open")
	.description("Open the application in the browser.")
	.action(openApplication);

const env = program.command("env").description("Manage environment variables.");
env.command("ls").description("List variables.").action(listVariables);
env
	.command("set <KEY=VALUE>")
	.description("Set a variable.")
	.option("--secret", "hide the value once set")
	.action((assignment: string, options: { secret?: boolean }) =>
		setVariable(assignment, options.secret),
	);

const domains = program.command("domains").description("Manage domains.");
domains.command("ls").description("List domains.").action(showDomains);
domains
	.command("add <hostname>")
	.description("Add a custom domain.")
	.action(addDomain);
domains
	.command("verify <hostname>")
	.description("Check a domain's DNS.")
	.action(verifyDomain);

await program.parseAsync().catch((error: unknown) => {
	if (!(error instanceof CliError)) throw error;
	console.error(styleText("red", error.message, { stream: process.stderr }));
	process.exitCode = 1;
});
