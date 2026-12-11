# @fetan/cli

The Fetan command line. Deploy and operate your applications from a project directory.

## Install

```sh
npm install -g @fetan/cli
```

## Usage

```sh
fetan login          # sign in through the browser
fetan link           # pick the team and application for this directory
fetan deploy         # upload the current directory and deploy it
fetan open           # open the application in the browser
```

## Commands

- `fetan login` — sign in with a device code.
- `fetan logout` — sign out and remove the stored token.
- `fetan whoami` — show the signed-in account.
- `fetan link` — link this directory to an application.
- `fetan deploy` — zip, upload and deploy this directory, streaming the build. Apps that deploy from a repository deploy on push instead.
- `fetan logs [--since <30m|2h|ISO>] [-f]` — show runtime logs.
- `fetan env ls` — list the linked application's variables.
- `fetan env set KEY=VALUE [--secret]` — set a variable.
- `fetan domains ls` — list the application's domains.
- `fetan domains add <hostname>` — attach a custom domain.
- `fetan domains verify <hostname>` — verify a domain's DNS and certificate.
- `fetan open` — open the application URL.

Set `FETAN_API_URL` to talk to another deployment (default `https://api.fetan.cloud`) and
`FETAN_TOKEN` to authenticate without a login file (for CI).

## Development

```sh
pnpm install
pnpm dev -- --help   # run from source
pnpm generate        # refresh the API types from the live OpenAPI document
```
