# Fetan CLI

The Fetan command line. Deploy and operate applications, databases, volumes, storage, and edge services from your terminal.

## Install

macOS / Linux:

```sh
curl -fsSL https://fetan.cloud/cli/install.sh | sh
```

Windows (PowerShell):

```powershell
irm https://fetan.cloud/cli/install.ps1 | iex
```

npm (Node `>=22.13`):

```sh
npm install -g @fetan/cli
```

## Usage

```sh
fetan login | logout | whoami     # sign in, sign out, or check session
fetan init                        # create an application and link directory
fetan link | unlink               # link or unlink the current directory
fetan deploy [--detach]           # deploy archive, git, or image apps
fetan deployments <cmd>           # ls, get, rollback, cancel
fetan apps <cmd>                  # ls, status, create, pause, resume, scale, rm
fetan logs [-f] [--source <s>]    # view or stream runtime, build, or cron logs
fetan ssh [--workload <id>]       # open an interactive container shell
fetan run -- <command...>         # run a command with app env vars
fetan env <cmd>                   # ls, set, import, pull, rm, link, unlink
fetan domains <cmd>               # ls, add, verify, primary, rm
fetan volumes <cmd>               # ls, create, resize, rm, snapshots, restore
fetan cron <cmd>                  # ls, create, enable, disable, rm, run, runs, logs
fetan db <cmd>                    # ls, get, create, rm, credentials, connect, backups
fetan registry <cmd>              # login, repos, tags
fetan storage <cmd>               # buckets, keys, ls, cp, rm
fetan ai <cmd>                    # models, keys, logs, log
fetan pulse <cmd>                 # ls, get, create, rm, secret, rotate-key, send, debug
fetan dns <cmd>                   # zones, records
fetan open                        # open the application in the browser
fetan upgrade                     # update the CLI to the latest version
```

Global flags: `--json`, `-q/--quiet`, `--team <id>`, `--app <id>`, `-y/--yes`.
Environment variables: `FETAN_TOKEN`, `FETAN_TEAM_ID`, `FETAN_APP_ID`, `FETAN_REGISTRY_KEY`.

## Development

```sh
pnpm install
pnpm dev -- --help   # run from source
pnpm generate        # refresh the API types from the live OpenAPI document
```

## Resources

- Resources: [Fetan](https://fetan.cloud) · [Docs](https://docs.fetan.cloud) · [Console](https://console.fetan.cloud)
- Feedback & bug reports: [GitHub Issues](https://github.com/fetancloud/cli/issues)
- License: [Apache-2.0](./LICENSE)
