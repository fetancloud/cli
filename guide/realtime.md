# Realtime

Pulse sends live updates to browsers and phones over WebSockets. It speaks the Pusher protocol, so use `pusher-js`, Laravel Echo or any Pusher server library.

```sh
fetan pulse ls --json
fetan pulse create acme-live --json
```

- The app id and secret stay on the server. Only the key goes in client code.
- Creating an app prints its secret. To pass the secret along without showing it:

```sh
fetan pulse secret acme-live --json | jq -r .secret | fetan env set FETAN_REALTIME_SECRET=- --secret
```

- Clients connect to `pulse.fetan.cloud` over TLS. `pusher-js` also wants a `cluster`, and any value works.
- Anyone with the key can read public channels. Use private channels for anything personal, and check access on the server.

Code for both sides: https://docs.fetan.cloud/pulse/quickstart.md

## Test it

```sh
fetan pulse send acme-live --channel public-orders --event order.updated --data '{"id":1}'
```

This reaches real clients. `fetan pulse debug acme-live` shows events as they happen until it's stopped.
