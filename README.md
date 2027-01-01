# Fetan CLI

The Fetan CLI lets you interact with Fetan Cloud from your terminal.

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

Cargo (Rust `>=1.89`):

```sh
cargo install fetan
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
fetan ssh [app] [-- <command>]   # open a container shell or run a command
fetan run -- <command...>         # run a command with app env vars
fetan env <cmd>                   # ls, set, import, pull, rm, link, unlink
fetan domains <cmd>               # ls, add, verify, primary, rm
fetan volumes <cmd>               # ls, create, resize, rm, snapshots, restore
fetan cron <cmd>                  # ls, create, enable, disable, rm, run, runs, logs
fetan db <cmd>                    # ls, get, create, update, rm, credentials, connect, tunnel, backups
fetan push <image> [repo[:tag]]   # push a local Docker image to the Fetan registry
fetan registry <cmd>              # login, repos, tags
fetan storage <cmd>               # buckets, keys, ls, cp, rm
fetan ai <cmd>                    # models, keys, logs, log
fetan pulse <cmd>                 # ls, get, create, rm, secret, rotate-key, send, debug
fetan dns <cmd>                   # zones, records
fetan tokens <cmd>                # create, ls, revoke organization API tokens
fetan open                        # open the application in the browser
fetan guide [topic]               # show how to use Fetan, for coding agents
fetan upgrade                     # update the CLI to the latest version
```

Global flags: `--json`, `-q/--quiet`, `--team <id>`, `--app <id>`, `-y/--yes`.

Environment variables: `FETAN_TOKEN`, `FETAN_TEAM_ID`, `FETAN_APP_ID`, `FETAN_REGISTRY_KEY`.

## Coding agents

`fetan guide` teaches an agent what Fetan offers and how to use it safely. Tell yours what you want:

```text
Run `fetan guide`, then get this project running on Fetan.
```

With the skill installed, your agent finds the guide on its own:

```sh
npx skills add fetancloud/cli
```

## Development

The recipes need [just](https://just.systems). Run `just` to list them.

```sh
just run --help   # run from source
just check        # run the same checks as CI
just build        # build the release binary
```

## Resources

- Resources: [Fetan](https://fetan.cloud) · [Docs](https://docs.fetan.cloud/cli) · [Console](https://console.fetan.cloud)
- Feedback & bug reports: [GitHub Issues](https://github.com/fetancloud/cli/issues)
- License: [Apache-2.0](./LICENSE)
