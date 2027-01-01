# Databases

Postgres and MySQL, backed up every day. Use what the project already uses, and Postgres if it doesn't say. Create the database in the app's region.

```sh
fetan db ls --json
fetan db create --name main --engine postgres --json
```

## Connect an app

The address is private, so it works from apps in the same team and nowhere else. This passes the URL along without printing it:

```sh
fetan db credentials main --json | jq -r .url | fetan env set DATABASE_URL=- --secret
```

Linking the database to the app in the console does the same and keeps working when the password changes. Suggest it for anything long-lived.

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

For a local tool, run `fetan db tunnel main` in the background and connect to the local port it prints.

## Backups

```sh
fetan db backups ls main --json
```

`fetan db backups restore <id>` replaces all current data, and anything newer than the backup is lost.
