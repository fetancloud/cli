# Apps and deployments

## Before the first deployment

- **Type.** A `service` has a URL. A `worker` doesn't. This can't change later, so a project with both needs two apps.
- **Source.** The CLI uploads a directory or runs a container image. Connecting a Git repository happens in the console, and then every push deploys.
- **Build.** Fetan detects most languages. Pass `--dockerfile <path>` if the project has a Dockerfile it relies on.
- **Port.** The server must listen on `0.0.0.0`, not `localhost`. Fetan finds the port itself, or pass `--port`.
- **Files.** Whatever the app writes to disk is gone after the next deployment. Use a bucket for uploads, or a volume if the app needs real files.
- **Upload.** The whole directory is sent, except `.git` and what `.gitignore` and `.fetanignore` list. Make sure they cover `.env` files and build output.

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
fetan deploy --app backend --dir . --wait --json
```

Use `apps create` for multiple apps in one directory. It leaves the directory link unchanged. Use a separate `--app` per deployment.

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

Move an existing app to an image or a directory upload instead of recreating it. Build settings carry over unless you pass new ones. Each command starts a deployment unless you add `--no-deploy`.

```sh
fetan apps source my-app --image <image> --json
fetan apps source my-app --dir . --json
fetan apps source my-app --dockerfile Dockerfile --target web --json
```

Leaving Git turns previews off. Connecting a Git repository needs the console.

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
