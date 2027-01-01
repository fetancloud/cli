# Variables and secrets

Find out what the app needs from its code and any `.env.example`, then compare that with what is set:

```sh
fetan env ls --json
```

## Set them

```sh
fetan env set LOG_LEVEL=info REGION=eu
fetan env import .env.production --secret
```

A change reaches the app on its next deployment, so finish with `fetan deploy --wait`.

Use `--secret` for anything private. It hides the value once it's set.

`KEY=-` reads one value from stdin. That keeps it out of your output and the shell history:

```sh
openssl rand -hex 32 | fetan env set SESSION_SECRET=- --secret
```

If only the user has the value, such as a payment key, give them the command to run instead of asking for the value in the chat.

## Share them

`--shared` sets a variable for the whole team. An app gets it once it's linked:

```sh
fetan env set SENTRY_ENV=production --shared
fetan env link SENTRY_ENV
```

An app's own variable wins over a shared one with the same name.

## Use them locally

`fetan run -- npm test` runs a command with the app's variables and writes nothing to disk. These are often production values, so think about what the command does.

`fetan env pull` writes them to `.env.local` for tools that need a file. Check that Git ignores it.
