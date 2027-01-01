# Troubleshoot

Start with what changed last: a deployment, a variable, a DNS record or the plan.

## A push did not deploy

Check `fetan apps status --json`. Compare the commit SHA with `application.last_skipped_push.sha`. A matching SHA with reason `watch_paths` means the push arrived and changed no watched files. Only the latest skip is stored. A missing match cannot confirm whether the webhook arrived.

## A deployment failed

```sh
fetan deployments ls --limit 5 --json
fetan deployments get <id> --json
fetan logs --build --json
fetan logs --deployment-id <id> --json
```

The error in `fetan deployments get <id>` says which half to look at.

- **The build failed.** The cause is near the end of the build logs. Try the same build on this machine if you can.
- **The build worked, but the app never became ready.** It crashed, or didn't answer within 5 minutes. Read the runtime logs. Usual causes are a missing variable, a wrong start command, a database it can't reach, too little memory, and a server that listens on `localhost`.

The previous version is still running, so there is time to fix it properly. Deploy again once something has changed.

## The app runs but misbehaves

```sh
fetan apps status --json
fetan logs --since 1h --level error --json
fetan logs --since 1h --search "timeout" --json
fetan ssh -- ls -la
```

- **It broke after a release.** Offer a rollback, then look for the cause.
- **A new variable has no effect.** The app needs another deployment.
- **The first request is slow.** The app was asleep. `fetan apps scale --min 1` keeps one instance running, which costs more.
- **Files disappeared.** They were on the container's disk. See `fetan guide deploy`.
- **Everything stopped at once.** The balance or spend limit may have run out. The user can check billing in the console.

## A command failed

| Code | Meaning |
|---|---|
| `not_signed_in`, `session_expired` | The user has to sign in |
| `reauth_required` | Sign in again with `fetan login` or use the approval flow below |
| `not_linked` | Run `fetan link --app <app>`, or pass `--app` |
| `input_required` | Pass the flag the message names |
| `confirmation_required` | Ask the user, then pass `--yes` |
| `not_found` | Check the name with `ls`. It may be in another team |
| `deployment_failed` | See above |
| `unreachable` | Check the connection |
| `timeout` | The request timed out |
| `gateway_error` | Fetan returned HTTP 502, 503 or 504. Check `error.status` |

## Approve token creation

For a stale saved session, use `fetan tokens create --name ci --team team_123 --reauth --json`. Read the `device_approval` event from stderr and show the user the approval URL and code. The CLI waits for approval and retries once. Pipe stdout directly to a secret store. This flow cannot replace `FETAN_TOKEN`.

Other codes come from Fetan's API, and the message explains them. A plan limit isn't something to work around. Tell the user what they've reached and what their options are.
