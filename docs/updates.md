# Update Nanocrew

Make a backup, get the new source, build it and start it. The first command prints the commit you have now, so keep that in case you need to go back:

```sh
git rev-parse HEAD
docker compose exec nanocrew nanocrew backup &&
    git pull &&
    docker compose up --build --detach --wait
```

The new version updates the database when it starts. The page is away for a few moments. Nanos get 20 seconds to finish what they're doing, and what they don't finish goes on after the update.

The last command waits until Nanocrew works, and fails if it doesn't.

## What changes for your nanos

These count once, for an install from before that change:

- **Web search.** Nanocrew now comes with [a search of its own](web-search.md#the-built-in-search). If you never saved a choice in Settings, under Apps > Web search, searches go there from now on. Before, their words went to Keenable, which you can still choose. The same goes for others on your install while you pay for a service and don't share it. If you run Nanocrew without its image, search is off until you choose a service.
- **Reading pages.** Nanos read pages without opening their browser, also when their computer has no internet access. [When a nano may read a page](web-search.md#when-a-nano-may-read-a-page) depends on your mode and your rules for opening pages and for sites. A rule that always allows opening pages doesn't count for a nano without internet access, because until now it couldn't go anywhere.
- **Memory.** Memories saved before Nanocrew marked them aren't marked as unchecked, even if a nano saved them after reading something from outside. Look through shared memory once, because all your nanos read it.
- **What their computers have.** Without `SANDBOX_IMAGE`, `SANDBOX_MEMORY` and `SANDBOX_PROCESSES`, they were plain Debian with 512 MB. Now they have [tools for code and documents, and a desktop](computers.md), and may use up to 2 GB each. That's about 1.2 GB to download. Files in `/workspace` stay, but what a nano installed elsewhere doesn't. To keep them as they were, set `SANDBOX_IMAGE=debian:trixie-slim` and `SANDBOX_MEMORY=512m` before you update.
- **Internet access.** Computers [at a provider](places.md) now have it unless you set `SANDBOX_NETWORK`. Set `SANDBOX_NETWORK=none` before you update to keep them offline. On your own machine they stay offline.
- **The image of their computers.** With `SANDBOX_IMAGE=ghcr.io/timborovkov/…`, nanos now [move to each new version by themselves](computers.md#keep-the-image-up-to-date). If you named one by its digest, with `@sha256:…`, take that off to get this too.
- **Computers.** They're [replaced once](computers.md#when-a-computer-is-replaced). With an older image, also read [what changes with a newer one](computers.md#if-you-have-an-older-image).

## If it fails

`docker compose logs nanocrew` says why. To go back, you need the version you had and the backup you just made. The backup's name has both, like `nanocrew-0.1.0-20270101-080000.tar`.

1. Stop it: `docker compose stop nanocrew`
2. Run `git checkout` with the commit you noted, and `docker compose build`. Once there's a fix, make a backup, and run `git checkout main && git pull && docker compose up --build --detach --wait`.
3. Put the backup back, and start:

    ```sh
    docker compose run --rm nanocrew nanocrew restore --replace storage/backups/nanocrew-0.1.0-20270101-080000.tar
    docker compose up --detach --wait
    ```

Whatever happened after the backup is lost.

Never start an older version without restoring its backup. The database may already be changed in ways it doesn't know, and it won't notice.

`docker compose exec nanocrew ls storage/backups` only works while Nanocrew runs. Otherwise use `docker compose run --rm nanocrew ls storage/backups`.

## From source to a release

There's no release yet. When there is one, only move to it if it's newer than the last time you ran `git pull`. An older one doesn't know what your database already has.

## One server at a time

Only one server can use a database. A new one waits up to 30 seconds for the old one to stop, and then refuses to start. Commands like `backup` work beside a running server. `restore` doesn't, so stop the server first. Stop it before `migrate` too, or restart it right after: a server that was started before the migrations expects the old database, and can't finish what nanos are working on until it's restarted.
