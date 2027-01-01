# Object storage

Use a bucket for files that people upload or download. It works with any S3 client.

```sh
fetan storage buckets ls --json
fetan storage buckets create acme-uploads --json
```

Bucket names are unique across Fetan and permanent, so start with the project's name. A bucket is private until the user makes it public in the console.

## Connect an app

Create a key for the app with only the access it needs, `read` or `read_write`. The secret is shown once, so keep the output in a shell variable and run this as one script:

```sh
key=$(fetan storage keys create acme-uploads --name api --permission read_write --json)
echo "$key" | jq -r .access_key_id | fetan env set S3_ACCESS_KEY_ID=-
echo "$key" | jq -r .secret | fetan env set S3_SECRET_ACCESS_KEY=- --secret
```

The endpoint is `https://storage.fetan.cloud` and the region is `auto`. Use the variable names the project expects. Code samples: https://docs.fetan.cloud/storage/s3-clients.md

For uploads from a browser, have the app create presigned URLs, and have the user add a CORS rule in the console.

## Move files

```sh
fetan storage ls acme-uploads --json
fetan storage cp ./logo.png fetan://acme-uploads/logo.png
fetan storage cp fetan://acme-uploads/logo.png ./logo.png
```

`fetan storage rm <bucket> <key>` deletes a file. With `--prefix` it deletes everything under that path.
