# Update Nanocrew

Make a backup, download the new version and start it:

```sh
docker compose exec nanocrew nanocrew backup &&
    docker compose pull &&
    docker compose up --detach --wait
```

If you built it from source, `docker compose pull` fails, because there's nothing to download. Get the new source and build that instead. The first command prints the commit you have now, so keep that in case you need to go back:

```sh
git rev-parse HEAD
docker compose exec nanocrew nanocrew backup &&
    git pull &&
    docker compose up --build --detach --wait
```

The new version updates the database when it starts. The page is away for a few moments. Nanos get 20 seconds to finish what they're doing, and what they don't finish goes on after the update.

The last command waits until Nanocrew works, and fails if it doesn't. If you set `NANOCREW_VERSION` in `.env`, change it before you start.

New versions can change `compose.yaml` too. Their release notes say so.

## What changes for your nanos

- **Web search.** After this update nanos search the web without anyone turning it on. The words of a search go to [Keenable](https://keenable.ai), along with your server's address. Keenable keeps them without a fixed limit and may use them to improve its service. To use something else or to turn search off, open Settings, then Web search. Do that before you give a nano new work.
- **Reading pages.** Nanos read pages without opening their browser, also when their computer has no internet access. The rules you have for opening pages and for sites count for that too. A nano without internet access asks you before it reads a page, or on Auto has a model check it, and on Never ask it can't read pages at all. A rule that always allows opening pages doesn't count for a nano without internet access, because until now it couldn't go anywhere.

## If it fails

`docker compose logs nanocrew` says why. To go back, you need the version you had and the backup you just made. The backup's name has both, like `nanocrew-0.1.0-20270101-080000.tar`.

1. Stop it: `docker compose stop nanocrew`
2. Put the old version in `.env`: `NANOCREW_VERSION=0.1.0`. From source, run `git checkout` with the commit you noted, and `docker compose build`. Once there's a fix, make a backup, and run `git checkout main && git pull && docker compose up --build --detach --wait`.
3. Put the backup back, and start:

    ```sh
    docker compose run --rm nanocrew nanocrew restore --replace storage/backups/nanocrew-0.1.0-20270101-080000.tar
    docker compose up --detach --wait
    ```

Whatever happened after the backup is lost.

Never start an older version without restoring its backup. The database may already be changed in ways it doesn't know, and it won't notice.

`docker compose exec nanocrew ls storage/backups` only works while Nanocrew runs. Otherwise use `docker compose run --rm nanocrew ls storage/backups`.

## From source to a release

Once there's a release, you can download the next versions instead of building them. Only do that with a release that's newer than the last time you ran `git pull`. An older one doesn't know what your database already has.

Make a backup, take the lines with `COMPOSE_FILE` and `COMPOSE_PATH_SEPARATOR` out of `.env`, and run `docker compose pull` and `docker compose up --detach --wait`.

## One server at a time

Only one server can use a database. A new one waits up to 30 seconds for the old one to stop, and then refuses to start. Commands like `backup` work beside a running server. `restore` doesn't, so stop the server first. Stop it before `migrate` too, or restart it right after: a server that was started before the migrations expects the old database, and can't finish what nanos are working on until it's restarted.
