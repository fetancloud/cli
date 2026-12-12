import { styleText } from "node:util";
import { Command } from "commander";
import { hoistGlobalFlags } from "#/argv";
import { CliError, type GlobalOptions, setGlobalOptions } from "#/cli";
import { login, logout, whoami } from "#/commands/account";
import {
	createAiKey,
	getAiLog,
	getAiModel,
	listAiKeys,
	listAiLogs,
	listAiModels,
	revokeAiKey,
} from "#/commands/ai";
import {
	createAppCommand,
	getApp,
	listApps,
	pauseApp,
	removeApp,
	resumeApp,
	scaleApp,
} from "#/commands/apps";
import {
	createCron,
	cronLogs,
	disableCron,
	enableCron,
	listCron,
	listCronRuns,
	removeCron,
	runCron,
} from "#/commands/cron";
import {
	connectDatabase,
	createDatabase,
	createDatabaseBackup,
	databaseCredentials,
	databaseMetrics,
	getDatabase,
	listDatabaseBackups,
	listDatabases,
	removeDatabase,
	removeDatabaseBackup,
	resizeDatabase,
	restoreDatabaseBackup,
} from "#/commands/db";
import { deploy } from "#/commands/deploy";
import {
	cancelDeployment,
	getDeployment,
	listDeployments,
	rollbackDeployment,
} from "#/commands/deployments";
import {
	addDnsRecord,
	addDnsZone,
	exportDnsRecords,
	getDnsZone,
	importDnsRecords,
	listDnsRecords,
	listDnsZones,
	removeDnsRecord,
	removeDnsZone,
} from "#/commands/dns";
import {
	addDomain,
	removeDomain,
	setPrimaryDomain,
	showDomains,
	verifyDomain,
} from "#/commands/domains";
import {
	importVariables,
	linkVariable,
	listVariables,
	pullVariables,
	removeVariable,
	setVariable,
	unlinkVariable,
} from "#/commands/env";
import { init, link, unlink } from "#/commands/link";
import { logs } from "#/commands/logs";
import { openApplication } from "#/commands/open";
import {
	createPulseApp,
	debugPulseApp,
	getPulseApp,
	listPulseApps,
	removePulseApp,
	revealPulseSecret,
	rotatePulseKey,
	sendPulseEvent,
} from "#/commands/pulse";
import {
	createRegistryRepo,
	listRegistryRepos,
	listRegistryTags,
	registryLogin,
	removeRegistryRepo,
	removeRegistryTag,
} from "#/commands/registry";
import { runCommand } from "#/commands/run";
import { ssh } from "#/commands/ssh";
import {
	copyObject,
	createBucket,
	createStorageKey,
	listBuckets,
	listObjects,
	listStorageKeys,
	removeBucket,
	removeObjects,
	revokeStorageKey,
} from "#/commands/storage";
import { maybeNotifyUpdate, upgrade } from "#/commands/upgrade";
import {
	createVolume,
	createVolumeSnapshot,
	deleteVolumeSnapshot,
	listVolumes,
	listVolumeSnapshots,
	removeVolume,
	resizeVolume,
	restoreVolumeSnapshot,
} from "#/commands/volumes";
import { version } from "#/package.json";

const program = new Command("fetan")
	.description("Deploy and manage Fetan applications.")
	.version(version)
	.enablePositionalOptions()
	.configureHelp({ showGlobalOptions: true })
	.option("--json", "output JSON")
	.option("-q, --quiet", "suppress progress output")
	.option("--team <id>", "override the team id")
	.option("--app <id>", "override the application id")
	.option("-y, --yes", "skip confirmation prompts")
	.hook("preAction", (command) => {
		setGlobalOptions(command.optsWithGlobals<GlobalOptions>());
	})
	.hook("postAction", (_, actionCommand) =>
		maybeNotifyUpdate(actionCommand.name()),
	);

program.command("login").description("Sign in.").action(login);
program.command("logout").description("Sign out.").action(logout);
program
	.command("whoami")
	.description("Show who you're signed in as.")
	.action(whoami);
program
	.command("link")
	.description("Link this directory to an application.")
	.option("--team <id>", "team id")
	.option("--app <id>", "application id or name")
	.action(link);
program
	.command("unlink")
	.description("Remove the directory link.")
	.action(unlink);
program
	.command("init")
	.description("Create an application and link this directory.")
	.option("--name <name>", "application name")
	.option("--region <code>", "region id or code")
	.option("--type <type>", "service or worker", "service")
	.option("--image <ref>", "deploy from a container image")
	.option("--size <size>", "instance size (nano..2xlarge)", "micro")
	.option("--port <port>", "HTTP port")
	.option("--dir <path>", "directory to archive")
	.option("--command <cmd>", "start command")
	.option("--build-command <cmd>", "build command")
	.option("--dockerfile <path>", "Dockerfile path")
	.option("--no-deploy", "create the application without starting a deployment")
	.action(init);
program
	.command("deploy")
	.description("Deploy the linked application.")
	.option("--dir <path>", "directory to archive")
	.option("-d, --detach", "return immediately after starting")
	.option("-w, --wait", "wait until an instance is running")
	.option("--commit <sha>", "commit sha (git apps)")
	.option("--branch <name>", "git branch (git apps)")
	.option("--image <ref>", "container image override (image apps)")
	.option("--no-cache", "disable build cache")
	.action(deploy);
program
	.command("logs [app]")
	.description("Show the application's logs.")
	.option("--source <source>", "runtime, build, or cron")
	.option("--build", "show build logs for the latest deployment")
	.option("--build-id <id>", "filter by build id")
	.option("--deployment-id <id>", "filter by deployment id")
	.option("--job-run-id <id>", "filter by cron run id")
	.option("--instance <name>", "filter by instance")
	.option("--stream <stream>", "stdout or stderr")
	.option("--level <level>", "debug, info, warn, or error")
	.option("-n, --limit <n>", "number of lines (1..1000)", "200")
	.option("--since <time>", "start at 30m, 2h or an ISO time ago")
	.option("--until <time>", "end at 30m, 2h or an ISO time ago")
	.option("--search <text>", "search log lines")
	.option("--timestamps", "print timestamps")
	.option("-f, --follow", "keep streaming new logs")
	.option("--no-follow", "print recent logs and exit")
	.action(logs);
program
	.command("open")
	.description("Open the application in the browser.")
	.action(openApplication);
program
	.command("upgrade")
	.description("Update the Fetan CLI to the latest version.")
	.option("--version <tag>", "install a specific release tag")
	.option("--force", "reinstall even if already up to date")
	.action(upgrade);
program
	.command("ssh [args...]")
	.alias("exec")
	.description(
		"Open an interactive shell or run a command (`-- <cmd...>`) in a running workload.",
	)
	.option("--workload <id>", "workload id or name")
	.passThroughOptions()
	.action(ssh);
program
	.command("run <command...>")
	.description("Run a local command with the application's environment.")
	.passThroughOptions()
	.action(runCommand);

const apps = program.command("apps").description("Manage applications.");
apps
	.command("ls")
	.description("List applications in the team.")
	.option("--search <query>", "filter by name")
	.option("--status <status>", "filter by status")
	.option("--limit <n>", "maximum results")
	.action(listApps);
apps
	.command("status [id]")
	.alias("get")
	.description("Show application status and instances.")
	.action(getApp);
apps
	.command("create")
	.description("Create a new application.")
	.option("--name <name>", "application name")
	.option("--region <code>", "region id or code")
	.option("--type <type>", "service or worker", "service")
	.option("--image <ref>", "deploy from a container image")
	.option("--size <size>", "instance size (nano..2xlarge)", "micro")
	.option("--port <port>", "HTTP port")
	.option("--dir <path>", "directory to archive")
	.option("--command <cmd>", "start command")
	.option("--build-command <cmd>", "build command")
	.option("--dockerfile <path>", "Dockerfile path")
	.option("--no-deploy", "create the application without starting a deployment")
	.action(createAppCommand);
apps
	.command("pause [id]")
	.description("Pause an application.")
	.action(pauseApp);
apps
	.command("resume [id]")
	.description("Resume a paused application.")
	.action(resumeApp);
apps
	.command("scale [id]")
	.description("Scale an application's workload.")
	.option("--min <n>", "minimum replicas")
	.option("--max <n>", "maximum replicas")
	.option("--size <size>", "instance size (nano..2xlarge)")
	.option("--workload <id>", "workload id or name")
	.action(
		(
			id: string | undefined,
			options: { min?: string; max?: string; size?: string; workload?: string },
		) => scaleApp(id, options),
	);
apps.command("rm [id]").description("Delete an application.").action(removeApp);

const deployments = program
	.command("deployments")
	.description("Manage deployments.");
deployments
	.command("ls")
	.description("List deployments.")
	.option("-n, --limit <n>", "number of deployments", "20")
	.option("--status <status>", "filter by status")
	.option("--branch <name>", "filter by branch")
	.action(listDeployments);
deployments
	.command("get <id>")
	.description("Show a deployment.")
	.action(getDeployment);
deployments
	.command("rollback <id>")
	.description("Roll back to a deployment.")
	.action(rollbackDeployment);
deployments
	.command("cancel <id>")
	.description("Cancel a deployment.")
	.action(cancelDeployment);

const env = program.command("env").description("Manage environment variables.");
env
	.command("ls")
	.description("List variables.")
	.option("--team", "list team-level variables")
	.option("--search <text>", "filter by key")
	.action(listVariables);
env
	.command("set <KEY=VALUE...>")
	.description("Set one or more variables (use KEY=- to read from stdin).")
	.option("--secret", "hide the value once set")
	.option("--team", "set as a team-level variable")
	.action(setVariable);
env
	.command("import <file>")
	.description("Import variables from a .env file.")
	.option("--secret", "mark imported variables as secrets")
	.option("--team", "import as team-level variables")
	.action(importVariables);
env
	.command("pull [file]")
	.description("Write application variables to a .env file.")
	.option("--stdout", "print to stdout instead of writing a file")
	.action(pullVariables);
env
	.command("rm <key>")
	.description("Delete a variable.")
	.option("--team", "delete a team-level variable")
	.action(removeVariable);
env
	.command("link <key>")
	.description("Link a team variable to the application.")
	.action(linkVariable);
env
	.command("unlink <key>")
	.description("Unlink a team variable from the application.")
	.action(unlinkVariable);

const domains = program.command("domains").description("Manage domains.");
domains.command("ls").description("List domains.").action(showDomains);
domains
	.command("add <hostname>")
	.description("Add a custom domain.")
	.option("--port <n>", "target port")
	.action(addDomain);
domains
	.command("verify <hostname>")
	.description("Check a domain's DNS.")
	.option("--wait", "wait until verification completes")
	.action(verifyDomain);
domains
	.command("primary <hostname>")
	.description("Set a domain as the primary domain.")
	.action(setPrimaryDomain);
domains
	.command("rm <hostname>")
	.description("Remove a custom domain.")
	.action(removeDomain);

const db = program.command("db").description("Manage databases.");
db.command("ls")
	.description("List databases in the team.")
	.option("--search <query>", "filter by name")
	.option("--engine <engine>", "filter by engine")
	.option("--status <status>", "filter by status")
	.action(listDatabases);
db.command("get <id>")
	.description("Show database details.")
	.action(getDatabase);
db.command("create")
	.description("Create a managed database.")
	.option("--name <name>", "database name")
	.option("--engine <engine>", "postgres, mysql, valkey, or libsql")
	.option("--version <version>", "engine version")
	.option("--region <code>", "region id or code")
	.option("--size <size>", "instance size (nano..2xlarge)", "micro")
	.option("--storage-mb <mb>", "disk size in MB", "1024")
	.action(createDatabase);
db.command("resize <id>")
	.alias("update")
	.description("Resize or update a managed database.")
	.option("--name <name>", "rename database")
	.option("--size <size>", "instance size (nano..2xlarge)")
	.option("--storage-mb <mb>", "disk size in MB (grow-only)")
	.option("--public", "enable public access")
	.option("--private", "disable public access")
	.option("--pitr", "enable point-in-time recovery")
	.option("--no-pitr", "disable point-in-time recovery")
	.option("--deletion-protection", "enable deletion protection")
	.option("--no-deletion-protection", "disable deletion protection")
	.option("--pooling", "enable Postgres connection pooling")
	.option("--no-pooling", "disable Postgres connection pooling")
	.option("--persistence <mode>", "Valkey persistence (none, rdb, aof)")
	.option("--maxmemory-policy <policy>", "Valkey maxmemory policy")
	.option("--innodb-buffer-pool-size-mb <mb>", "MySQL InnoDB buffer pool in MB")
	.option("--max-connections <n>", "MySQL max_connections")
	.option("--performance-schema", "enable MySQL performance_schema")
	.option("--no-performance-schema", "disable MySQL performance_schema")
	.action(resizeDatabase);
db.command("metrics <id>")
	.description("Show CPU, memory, and disk usage for a database.")
	.option("--range <range>", "1h, 24h, 7d, or 30d", "24h")
	.action(databaseMetrics);
db.command("rm <id>").description("Delete a database.").action(removeDatabase);
db.command("credentials <id>")
	.description("Show or rotate database connection credentials.")
	.option("--rotate", "rotate the database password")
	.action(databaseCredentials);
db.command("connect <id>")
	.description("Run queries, commands, or an interactive shell.")
	.option("--sql <query>", "execute a SQL query")
	.option("--cmd <args...>", "execute a Valkey command")
	.option("--write", "allow write operations")
	.option("-n, --limit <n>", "maximum SQL rows to return", "100")
	.action(connectDatabase);

const dbBackups = db.command("backups").description("Manage database backups.");
dbBackups
	.command("ls <databaseId>")
	.description("List backups for a database.")
	.action(listDatabaseBackups);
dbBackups
	.command("create <databaseId>")
	.description("Create a database backup.")
	.action(createDatabaseBackup);
dbBackups
	.command("rm <backupId>")
	.description("Delete a database backup.")
	.action(removeDatabaseBackup);
dbBackups
	.command("restore <backupId>")
	.description("Restore a backup into a new database.")
	.requiredOption("--name <name>", "new database name")
	.option("--target-time <iso>", "point-in-time recovery timestamp")
	.action(restoreDatabaseBackup);

const cron = program.command("cron").description("Manage cron jobs.");
cron.command("ls").description("List cron jobs.").action(listCron);
cron
	.command("create")
	.description("Create a cron job.")
	.requiredOption("--name <name>", "job name")
	.requiredOption("--schedule <expr>", "cron expression")
	.requiredOption("--command <cmd>", "command to run")
	.option("--timezone <tz>", "IANA timezone", "UTC")
	.option("--size <size>", "instance size (nano..2xlarge)", "micro")
	.option("--disabled", "create the job disabled")
	.action(
		(options: {
			name: string;
			schedule: string;
			command: string;
			timezone?: string;
			size?: string;
			disabled?: boolean;
		}) =>
			createCron({
				name: options.name,
				schedule: options.schedule,
				command: options.command,
				timezone: options.timezone,
				size: options.size,
				enabled: !options.disabled,
			}),
	);
cron
	.command("enable <id>")
	.description("Enable a cron job.")
	.action(enableCron);
cron
	.command("disable <id>")
	.description("Disable a cron job.")
	.action(disableCron);
cron.command("rm <id>").description("Delete a cron job.").action(removeCron);
cron
	.command("run <id>")
	.description("Trigger a cron job immediately.")
	.action(runCron);
cron
	.command("runs [workloadId]")
	.description("List cron job runs.")
	.option("-n, --limit <n>", "number of runs", "20")
	.action(listCronRuns);
cron
	.command("logs <runId>")
	.description("Show logs for a cron run.")
	.option("-n, --limit <n>", "number of lines", "200")
	.option("--timestamps", "print timestamps")
	.option("-f, --follow", "keep streaming logs")
	.action(cronLogs);

const volumes = program.command("volumes").description("Manage volumes.");
volumes.command("ls").description("List volumes.").action(listVolumes);
volumes
	.command("create")
	.description("Create a volume.")
	.requiredOption("--name <name>", "volume name")
	.requiredOption("--mount <path>", "mount path inside the container")
	.requiredOption("--size-mb <mb>", "volume size in MB")
	.action(createVolume);
volumes
	.command("resize <volumeId>")
	.description("Resize a volume.")
	.requiredOption("--size-mb <mb>", "new size in MB")
	.action(resizeVolume);
volumes
	.command("rm <volumeId>")
	.description("Delete a volume.")
	.action(removeVolume);
volumes
	.command("snapshots <volumeId>")
	.description("List snapshots for a volume.")
	.action(listVolumeSnapshots);
volumes
	.command("snapshot <volumeId>")
	.description("Create a snapshot of a volume.")
	.action(createVolumeSnapshot);
volumes
	.command("delete-snapshot <volumeId> <snapshotId>")
	.description("Delete a volume snapshot.")
	.action(deleteVolumeSnapshot);
volumes
	.command("restore <volumeId> <snapshotId>")
	.description("Restore a volume from a snapshot.")
	.action(restoreVolumeSnapshot);

const registry = program
	.command("registry")
	.description("Manage the container registry.");
registry
	.command("login")
	.description("Log Docker in to the Fetan container registry.")
	.option("--key <apiKey>", "organization API key")
	.action(registryLogin);
const registryRepos = registry
	.command("repos")
	.description("Manage registry repositories.");
registryRepos
	.command("ls")
	.description("List repositories.")
	.option("--search <query>", "filter by name")
	.action(listRegistryRepos);
registryRepos
	.command("create <name>")
	.description("Create a repository.")
	.option("--description <text>", "repository description")
	.action(createRegistryRepo);
registryRepos
	.command("rm <id>")
	.description("Delete a repository.")
	.action(removeRegistryRepo);
const registryTags = registry
	.command("tags")
	.description("Manage repository tags.");
registryTags
	.command("ls <repo>")
	.description("List tags in a repository.")
	.option("--search <query>", "filter by tag name")
	.action(listRegistryTags);
registryTags
	.command("rm <repo> <tag>")
	.description("Delete a tag from a repository.")
	.action(removeRegistryTag);

const storage = program
	.command("storage")
	.description("Manage object storage buckets, objects, and keys.");
const storageBuckets = storage
	.command("buckets")
	.description("Manage storage buckets.");
storageBuckets
	.command("ls")
	.description("List buckets.")
	.option("--search <query>", "filter by name")
	.action(listBuckets);
storageBuckets
	.command("create <name>")
	.description("Create a bucket.")
	.option("--region <code>", "region id or code")
	.action(createBucket);
storageBuckets
	.command("rm <id>")
	.description("Delete a bucket.")
	.action(removeBucket);
const storageKeys = storage
	.command("keys")
	.description("Manage storage access keys.");
storageKeys
	.command("ls")
	.description("List storage keys.")
	.option("--bucket <id>", "filter by bucket")
	.action(listStorageKeys);
storageKeys
	.command("create")
	.description("Create a storage access key.")
	.requiredOption("--name <name>", "key name")
	.option("--permission <perm>", "read or read_write", "read")
	.option("--bucket <id...>", "restrict to specific bucket(s)")
	.action(createStorageKey);
storageKeys
	.command("revoke <id>")
	.description("Revoke a storage access key.")
	.action(revokeStorageKey);
storage
	.command("ls <bucket> [prefix]")
	.description("List objects in a bucket.")
	.option("--search <query>", "filter by key prefix")
	.action(listObjects);
storage
	.command("cp <src> <dst>")
	.description("Copy a file to or from a bucket (fetan://<bucket>/<key>).")
	.action(copyObject);
storage
	.command("rm <bucket> <keys...>")
	.description("Delete objects or prefixes in a bucket.")
	.option("--prefix", "delete keys as prefixes")
	.action(removeObjects);

const ai = program.command("ai").description("Manage the AI Gateway.");
const aiModels = ai.command("models").description("Browse AI models.");
aiModels
	.command("ls")
	.description("List available models.")
	.option("--search <query>", "search model names")
	.option("--author <author>", "filter by author")
	.option(
		"--capability <cap>",
		"tools, reasoning, structured_outputs, or vision",
	)
	.action(listAiModels);
aiModels
	.command("get <id>")
	.description("Show model details and pricing.")
	.action(getAiModel);
const aiKeys = ai.command("keys").description("Manage AI Gateway keys.");
aiKeys.command("ls").description("List AI keys.").action(listAiKeys);
aiKeys
	.command("create")
	.description("Create an AI Gateway key.")
	.requiredOption("--name <name>", "key name")
	.option("--budget-santim <n>", "monthly spend cap in santim")
	.option("--expires <iso>", "expiration timestamp")
	.action(createAiKey);
aiKeys
	.command("revoke <id>")
	.description("Revoke an AI Gateway key.")
	.action(revokeAiKey);
ai.command("logs")
	.description("List recent AI Gateway request logs.")
	.option("--key-id <id>", "filter by key id")
	.option("--model <id>", "filter by model id")
	.option("--status <status>", "success or error")
	.option("-n, --limit <n>", "number of entries (1..100)", "20")
	.action(listAiLogs);
ai.command("log <id>")
	.description("Show an AI Gateway request log entry.")
	.action(getAiLog);

const pulse = program
	.command("pulse")
	.description("Manage Pulse realtime apps.");
pulse
	.command("ls")
	.description("List Pulse apps.")
	.option("--search <query>", "filter by name")
	.option("--status <status>", "active or disabled")
	.action(listPulseApps);
pulse.command("get <id>").description("Show a Pulse app.").action(getPulseApp);
pulse
	.command("create <name>")
	.description("Create a Pulse app.")
	.option("--client-events", "allow client-to-client events")
	.option("--user-auth", "require user authentication")
	.option("--origin <origin...>", "allowed origins")
	.action(createPulseApp);
pulse
	.command("rm <id>")
	.description("Delete a Pulse app.")
	.action(removePulseApp);
pulse
	.command("secret <id>")
	.description("Reveal a Pulse app secret.")
	.action(revealPulseSecret);
pulse
	.command("rotate-key <id>")
	.description("Rotate a Pulse app secret.")
	.option("--grace-hours <n>", "grace window in hours (1..720)")
	.action(rotatePulseKey);
pulse
	.command("send <id>")
	.description("Publish a Pulse event.")
	.requiredOption("--channel <channel>", "channel name")
	.requiredOption("--event <event>", "event name")
	.requiredOption("--data <json>", "event payload string")
	.option("--socket-id <id>", "exclude sender socket id")
	.action(sendPulseEvent);
pulse
	.command("debug <id>")
	.description("Stream live Pulse events.")
	.action(debugPulseApp);

const dns = program
	.command("dns")
	.description("Manage domains and DNS records.");
const dnsZones = dns.command("zones").description("Manage DNS zones.");
dnsZones
	.command("ls")
	.description("List domains in the team.")
	.option("--search <query>", "filter by domain name")
	.option("--status <status>", "filter by status")
	.action(listDnsZones);
dnsZones
	.command("get <name>")
	.description("Show domain details.")
	.action(getDnsZone);
dnsZones
	.command("add <name>")
	.description("Add a domain zone.")
	.action(addDnsZone);
dnsZones
	.command("rm <name>")
	.description("Remove a domain zone.")
	.action(removeDnsZone);

const dnsRecords = dns.command("records").description("Manage DNS records.");
dnsRecords
	.command("ls <domain>")
	.description("List DNS records for a domain.")
	.option("--type <type>", "filter by record type")
	.option("--search <query>", "search records")
	.option("--page <n>", "page number")
	.action(listDnsRecords);
dnsRecords
	.command("add <domain>")
	.description("Add a DNS record.")
	.requiredOption("--type <type>", "record type (A, AAAA, CNAME, TXT, MX, ...)")
	.requiredOption("--name <name>", "record name")
	.requiredOption("--content <content>", "record value")
	.option("--ttl <seconds>", "TTL in seconds (1..86400)")
	.option("--proxied", "proxy traffic through the edge")
	.option("--priority <n>", "priority (0..65535)")
	.option("--comment <text>", "record comment")
	.action(addDnsRecord);
dnsRecords
	.command("rm <domain> <id>")
	.description("Delete a DNS record.")
	.action(removeDnsRecord);
dnsRecords
	.command("import <domain> <file>")
	.description("Import DNS records from a BIND zone file.")
	.action(importDnsRecords);
dnsRecords
	.command("export <domain> [file]")
	.description("Export DNS records as a BIND zone file.")
	.action(exportDnsRecords);

await program
	.parseAsync(hoistGlobalFlags(process.argv))
	.catch((error: unknown) => {
		if (!(error instanceof CliError)) throw error;
		console.error(styleText("red", error.message, { stream: process.stderr }));
		process.exitCode = 1;
	});
