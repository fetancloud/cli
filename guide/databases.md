# Databases

Postgres and MySQL, backed up every day. Use what the project already uses, and Postgres if it doesn't say. Create the database in the app's region.

```sh
fetan db ls --json
fetan db create --name main --engine postgres --json
```

## Connect an app

A managed connection provides DATABASE_URL inside the application without copying the password. The database must be in the same team.

```sh
fetan connections add main --prefix DATABASE
fetan connections ls --json
fetan deploy --wait
```

For a new application, use `fetan init --name backend --connect main` to connect before the first deployment. Remove a connection with `fetan connections rm main` and redeploy. An app or team variable named DATABASE_URL overrides the connection.

Each database takes about 20 connections, so give the app a small pool. Postgres also has a pooled address for apps with many instances. The console shows it.

## Migrations

Use the project's own migration tool. Either run it as part of the app's start command, have the user set a pre-deploy command in the console, or run it from here through a tunnel. Make a backup first if there is data to lose:

```sh
fetan db backups create main
```

## Look at the data

```sh
fetan db connect main --sql "select count(*) from users" --json
```

Queries are read-only and return 100 rows unless you pass `--limit`. `--write` allows changes, so show the user the statement first. Ask only for the columns you need, because rows can hold personal data.

## Local migrations

Run a trusted command through the tunnel. Fetan passes the local connection URL to that command as `DATABASE_URL`, closes the tunnel when it exits and returns its exit code.

```sh
fetan db tunnel main -- pnpm drizzle-kit migrate
```

For a long-running tunnel, `fetan db tunnel main` prints the local host and port. Use `--port-only` for the port or `--json` for both fields. Only `--url` prints a URL containing credentials. Keep it out of logs.

If a connection drops while the tunnel is still listening, reconnect the client on the same port. Check transaction state before repeating any write.

## Backups

```sh
fetan db backups ls main --json
```

`fetan db backups restore <id>` replaces all current data, and anything newer than the backup is lost.
