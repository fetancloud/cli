# Apps and deployments

## Before the first deployment

- **Type.** A `service` has a URL. A `worker` doesn't. This can't change later, so a project with both needs two apps.
- **Source.** Create from a directory or container image. Once a Git account is connected in the console, switch an existing app to a repository with `fetan apps source my-app --git acme/shop`.
- **Build.** Fetan detects most languages. Pass `--dockerfile <path>` if the project has a Dockerfile it relies on.
- **Port.** The server must listen on `0.0.0.0`, not `localhost`. Fetan finds the port itself, or pass `--port`.
- **Files.** Whatever the app writes to disk is gone after the next deployment. Use a bucket for uploads, or a volume if the app needs real files.
- **Upload.** The CLI checks the name and requested hostname before archiving. It reuses the last successful upload from this directory if the archive is unchanged and still available to the same team in the same region. The archive includes the whole directory except `.git` and what `.gitignore` and `.fetanignore` list. Make sure they cover `.env` files and build output.

## Create one

If the app needs nothing else to start:

```sh
fetan init --name my-api --json
```

If it needs variables, a database or a volume first, create it without deploying:

```sh
fetan init --name my-api --no-deploy --json
fetan env set LOG_LEVEL=info
fetan volumes create --name data --mount /data --size 1
fetan deploy --wait --json
```

`fetan init` links the directory and doesn't wait for the deployment. Use `fetan link --app <app>` for an app that already exists. Volumes need a paid plan and limit the app to one instance.

For services, use the returned `url` rather than guessing the hostname. Pass `--subdomain my-portal` to pick one. Workers have no URL. With `--no-deploy`, `deploymentId` is null.

## Monorepos

Run these from the repository root to share the build context. Each app keeps its Dockerfile target for later deployments.

```sh
fetan apps create --name portal --dockerfile Dockerfile --target web --json
fetan apps create --name backend --dockerfile Dockerfile --target api --connect main --json
```

Use `apps create` for multiple apps in one directory. It leaves the directory link unchanged. Each create starts its first deployment unless you pass `--no-deploy`. Inspect the returned ID with `fetan deployments get <id> --json`. Use a separate `--app` for later deployments.

## Release a change

```sh
fetan deploy --wait --json      # returns once an instance runs
fetan deploy --detach --json    # returns a deployment id at once
fetan deployments get <id> --json
```

If a gateway error interrupts submission, check `fetan deployments ls --json` before starting another release. For a known deployment ID, use `fetan deployments get <id> --json`. The CLI retries temporary gateway errors only when reading status.

For an app connected to Git, `fetan deploy` builds the pushed commit, not local changes. If a deployment fails, the previous version keeps running.

## Container images

```sh
fetan push my-app:v1 --json
fetan init --name my-app --image <image> --json
fetan deploy --image <image> --wait --json
```

The first command uploads a local Docker image, creates the repository if needed and prints the full image name for the other two. Use a new tag for every version instead of `latest`, so a rollback means something.

## Switch source

Switch an existing app between Git, an image and an upload. Build settings carry over unless you pass new ones. Each command starts a deployment unless you add `--no-deploy`.

```sh
fetan apps source my-app --image <image> --json
fetan apps source my-app --dir . --json
fetan apps source my-app --dockerfile Dockerfile --target web --json
```

Leaving Git turns previews off. To use Git, connect the account in the console once and share it with the team. Find the installation ID with the first command.

```sh
fetan integrations ls --json
fetan integrations repos --installation inst_123 --search shop --json
fetan integrations branches --installation inst_123 --repository acme/shop --json
fetan apps source my-app --git acme/shop --branch main --root / --target backend --json
```

The CLI checks repository and branch access before saving. If several accounts could match, add `--installation inst_123`. A new repository uses its default branch unless you pass `--branch`. Use `--root /` for the repository root. A target uses the configured Dockerfile or `Dockerfile` if there isn't one.

Add `--wait` to follow the deployment started by the source change. Running a separate `fetan deploy` starts another deployment and can cancel the first one. If a deployment is replaced, the wait exits with an error. Check `error.cancellation.replacement` in JSON for the replacement ID, trigger and commit.

Switching from an upload or image enables automatic deployments. Switching between Git repositories keeps auto-deploy and watch paths. Check them after the switch. `--no-deploy` skips only the initial deployment.

To build only when the app or a shared dependency changes, include every pattern in one command. Quote globs to keep your shell from expanding them.

```sh
fetan apps source my-app --watch 'apps/api/**' --watch 'packages/shared/**'
fetan apps source my-app --clear-watch
```

Paths are relative to the configured root. Use `--root /` with `--git` to watch multiple directories across a repository. Watch flags alone update the next push without deploying. Clearing them makes every push to the configured branch eligible again.

## Run and resize

```sh
fetan apps status --json
fetan apps scale --size small
fetan apps scale --min 1 --max 3
```

With `--min 0` a service sleeps when idle. That costs less, but the first request afterwards is slower. Workers need at least one instance.

## Roll back

```sh
fetan deployments ls --json
fetan deployments rollback <id>
```

This brings back the old image, not old data or a database migration.
