# Cron jobs

A cron job starts a new instance of the linked app's current image, with its variables, runs a command and stops. The app must be deployed first.

```sh
fetan cron create --name cleanup --schedule "0 3 * * *" --command "node cleanup.js"
fetan cron ls --json
```

- Times are in UTC unless you pass `--timezone`, such as `--timezone Africa/Addis_Ababa`.
- If a run is still going when the next one is due, the next one is skipped.
- The Lite plan allows one run every 15 minutes at most.
- Make the command safe to run twice, and have it exit with an error when it fails.

Test a new job once instead of waiting for its schedule. This does the real work, so check what the command changes:

```sh
fetan cron run cleanup
fetan cron runs cleanup --json
fetan cron logs <run>
```

`fetan cron disable cleanup` stops the schedule without deleting the job.
