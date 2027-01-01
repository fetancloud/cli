# AI Gateway

One OpenAI-compatible endpoint for models from several providers, paid from the Fetan balance. It needs a paid plan.

```sh
fetan ai models ls --json
fetan ai keys ls --json
```

Take model ids from that list, not from memory.

## Connect an app

Create one key for each app, with a monthly limit the user agrees to. The limit is in santim, and 100 santim is 1 birr. The secret is shown once, so pipe it straight into the app:

```sh
fetan ai keys create --name my-api --budget-santim 50000 --json | jq -r .secret | fetan env set FETAN_AI_KEY=- --secret
```

In the code, point the OpenAI SDK at `https://ai.fetan.cloud/v1` and use `FETAN_AI_KEY` as the API key. Call it from the server, never from the browser. Examples: https://docs.fetan.cloud/ai/quickstart.md

## Look into a problem

```sh
fetan ai logs --status error --json
fetan ai log <id> --json
```

- `401`: the key is wrong, expired or revoked.
- `403`: the plan doesn't include the gateway.
- `429`: a monthly limit is used up. Raising it is the user's choice.
