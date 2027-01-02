---
name: fetan
description: Host, run and debug software on Fetan Cloud with the `fetan` CLI. Covers web apps, workers, cron jobs, Postgres and MySQL, object storage, domains and DNS, realtime channels, an AI gateway and a container registry. Use when the user names Fetan, or when a project that runs on Fetan needs hosting, configuration, data access or debugging. Signs of one are a `.fetan` directory, a `fetan.json` file, `FETAN_*` variables and `*.fetan.app` URLs.
---

# Fetan

Fetan Cloud runs containers and the services around them. A team owns everything, and its apps and databases reach each other over a private network. A directory can be linked to one app, which commands then use by default.

## Services

| The project needs                                 | Use                                     | Commands                 | Topic       |
| ------------------------------------------------- | --------------------------------------- | ------------------------ | ----------- |
| A website, API or anything with a URL             | App of type `service`                   | `init`, `deploy`, `apps` | `deploy`    |
| A queue consumer, bot or other background process | App of type `worker`                    | `init`, `deploy`, `apps` | `deploy`    |
| Something that runs on a schedule                 | Cron job on an app                      | `cron`                   | `cron`      |
| Configuration and secrets                         | Variables                               | `env`                    | `env`       |
| Relational data                                   | Postgres or MySQL                       | `db`                     | `databases` |
| Uploads, media and backups                        | Storage bucket                          | `storage`                | `storage`   |
| Files on disk that survive a deployment           | Volume                                  | `volumes`                | `deploy`    |
| Its own domain, or DNS records                    | Domains                                 | `domains`, `dns`         | `domains`   |
| Live updates in the browser                       | Pulse, which speaks the Pusher protocol | `pulse`                  | `realtime`  |
| Language models                                   | AI Gateway, which is OpenAI-compatible  | `ai`                     | `ai`        |
| A place for container images                      | Registry                                | `push`, `registry`       | `deploy`    |

Read a topic before you work on it, as in `fetan guide databases`. There is also `troubleshoot`. Topics come with the CLI, so they match the installed version. Use `--help` on any command for its flags, and https://docs.fetan.cloud/llms.txt for plans, limits, prices and everything else.

## How to work

1. **Look first.** Read the project to learn what it needs: its framework, start command, port, variables, database and where it writes files. Then see what already exists with `fetan apps ls --json` and the `ls` command of each service you might use. Reuse it instead of creating a second one.
2. **Choose the least that works.** Most projects need one app and maybe a database. Don't add a service because it's available.
3. **Agree on what matters.** You don't need permission to look around, or to deploy when that was the request. Before you create something that costs money, tell the user what it is and why the project needs it.
4. **Make the change**, in the code as well if it needs one.
5. **Check the result.** A finished command isn't proof. Request the URL, query the table or read the logs, then tell the user what you did, where it runs and what is left for them.

If something fails, find the cause before you try again. Trying the same thing twice rarely helps.

## Ask first

Get a clear yes before you:

- delete, pause, restore, roll back, rotate or revoke anything
- write to a database, or change a variable or DNS record that is already in use
- deploy to an app that real people use, unless that was the request

Most of these commands ask for confirmation, and `--yes` skips it. Pass it only after the user agreed to that exact action. Some commands, such as `fetan apps pause` and `fetan env set LOG_LEVEL=debug`, don't ask at all.

Keep secrets out of your output, the code and Git. Many commands print them, including `fetan env ls`, `fetan db credentials <database>` and every command that creates a key. Pipe the value to where it belongs, as `fetan guide env` shows.

## Using the CLI

- `--json` prints the result to stdout. A failure goes to stderr as `{"error":{"code","message"}}`, and the message usually names the fix. A mistyped command exits with 2 and prints plain text.
- Nobody can answer a prompt for you, so pass every choice as a flag. `input_required` means one is missing.
- `--app <app>` works on an app without linking it, and `--team <id>` picks a team. Check them before a change, because a linked directory can point to production.
- `fetan logs --follow`, `fetan db tunnel <database>`, `fetan pulse debug <app>` and a shell run until they're stopped. For a migration, run `fetan db tunnel <database> -- <command>` to pass a local `DATABASE_URL` directly to the child process. A standalone tunnel prints the host and port by default. Keep `--url` output private.

## Install and sign in

`fetan whoami` shows whether the user is signed in. If there is no such command, offer the user the method that fits their machine:

- macOS and Linux: `curl -fsSL https://fetan.cloud/cli/install.sh | sh`
- Windows PowerShell: `irm https://fetan.cloud/cli/install.ps1 | iex`
- npm: `npm install -g @fetan/cli`
- Cargo: `cargo install fetan`

If the user isn't signed in (`not_signed_in` or `session_expired`), run `fetan login` in the background and give them the link and code it prints. They approve it in their browser. In CI, set `FETAN_TOKEN` and `FETAN_TEAM_ID` instead.

## Git deployments

Run `fetan integrations ls --json` to find accounts shared with the team. Use `fetan integrations repos --installation <id> --json` and `fetan integrations branches --installation <id> --repository <owner/repo> --json` to check the source. Switch with `fetan apps source <app> --git <owner/repo> --installation <id> --branch main --root / --json`. Use `--wait` to follow that deployment or `--no-deploy` to save without deploying. Starting a separate deploy can cancel the first one. If it does, inspect `error.cancellation.replacement`. Repeat `--watch 'apps/api/**'` for each pattern relative to the configured root. Setting watch paths alone does not deploy. Check `application.last_skipped_push` in `fetan apps status --json` if a push didn't deploy.

## What needs the console

Send the user to https://console.fetan.cloud to install a Git provider, set health checks or a pre-deploy command, make a bucket public, buy a domain, or change the plan and spend limits.
