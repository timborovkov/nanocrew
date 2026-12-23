# Update Nanocrew

Make a backup, download the new version and start it:

```sh
docker compose exec nanocrew nanocrew backup &&
    docker compose pull &&
    docker compose up --detach --wait
```

If you built it from source, get the new source and build that instead:

```sh
docker compose exec nanocrew nanocrew backup &&
    git pull &&
    docker compose up --build --detach --wait
```

The new version updates the database when it starts. The page is away for a few moments. Nanos get 20 seconds to finish what they're doing, and what they don't finish goes on after the update.

The last command waits until Nanocrew works, and fails if it doesn't. If you set `NANOCREW_VERSION` in `.env`, change it before you start.

New versions can change `compose.yaml` too. Their release notes say so.

## If it fails

`docker compose logs nanocrew` says why. To go back, you need the version you had and the backup you just made. The backup's name has both, like `nanocrew-0.1.0-20270101-080000.tar`.

1. Stop it: `docker compose stop nanocrew`
2. Put the old version in `.env`: `NANOCREW_VERSION=0.1.0`. From source, check out the commit you had, and run `docker compose build`.
3. Put the backup back, and start:

    ```sh
    docker compose run --rm nanocrew nanocrew restore --replace storage/backups/nanocrew-0.1.0-20270101-080000.tar
    docker compose up --detach --wait
    ```

Whatever happened after the backup is lost.

Never start an older version without restoring its backup. The database may already be changed in ways it doesn't know, and it won't notice.

`docker compose exec nanocrew ls storage/backups` only works while Nanocrew runs. Otherwise use `docker compose run --rm nanocrew ls storage/backups`.

## One server at a time

Only one server can use a database. A new one waits up to 30 seconds for the old one to stop, and then refuses to start. Commands like `backup` and `migrate` work beside a running server. `restore` doesn't, so stop the server first.
