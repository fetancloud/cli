# Domains and DNS

Every service already has a `*.fetan.app` URL. The `domains` commands put your own hostname on an app. The `dns` commands edit the records of a domain whose DNS is hosted at Fetan.

## Put a hostname on an app

This needs a paid plan.

```sh
fetan domains add app.example.com --json
fetan domains verify app.example.com --json
```

The first command returns the records to create: a `TXT` record that proves ownership and a `CNAME` record that points to the app. Where they go depends on who hosts the DNS:

- **Fetan:** `fetan dns zones ls --json` lists the domain. Add them as shown below.
- **Anyone else:** give the user the exact records to add there.

```sh
fetan dns records ls example.com --json
fetan dns records add example.com --type CNAME --name app --content my-api.fetan.app
```

DNS can take a while to spread, so a failed check right after a change is normal. The certificate follows by itself. `fetan domains primary app.example.com` makes it the app's main address.

## Be careful

- A wrong record can take down a website or email. Look at the existing records first and change only the one you need.
- Save a copy before larger changes with `fetan dns records export example.com`.
- Moving a domain's nameservers to Fetan moves all its records. Add every existing one first.
