# Fetan CLI

The Fetan command line. Deploy and operate your applications from a project directory.

## Install

```sh
npm install -g @fetan/cli
```

## Usage

```sh
fetan login                             # sign in with a device code
fetan logout                            # sign out and remove the stored token
fetan whoami                            # show the signed-in account
fetan link                              # link this directory to an application
fetan deploy                            # zip, upload, and deploy (repo apps deploy on push)
fetan logs [--since <30m|2h|ISO>] [-f]  # show runtime logs
fetan env ls                            # list the linked application's variables
fetan env set KEY=VALUE [--secret]      # set a variable
fetan domains ls                        # list the application's domains
fetan domains add <hostname>            # attach a custom domain
fetan domains verify <hostname>         # verify a domain's DNS and certificate
fetan open                              # open the application in the browser
```

Use `FETAN_TOKEN` env var to authenticate without the login flow.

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
