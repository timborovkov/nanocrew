# Back up and restore

## Back up

```sh
docker compose exec nanocrew nanocrew backup
```

This saves one file and prints where it is. Nanocrew can keep running. In the file are:

- the database, as it was at one moment
- the files you sent to nanos
- the key that saved API keys are encrypted with
- each nano's own files, from `/workspace`

> [!WARNING]
> Whoever has this file has your key, your API keys and everything you told your nanos. Only its owner can read it, so keep it that way wherever you copy it, and encrypt it before it goes to a service you don't run.

It's saved in the same volume as Nanocrew's data, so copy it off the machine:

```sh
docker compose cp nanocrew:/app/storage/backups/nanocrew-0.1.0-20270101-080000.tar .
```

Old backups aren't deleted for you. `docker compose exec nanocrew ls -lh storage/backups` lists them.

Not in the file:

- Your `.env`. Keep a copy of it too.
- Anything a nano installed outside `/workspace`.
- On Railway, nanos' own files, because each nano's are on a machine of its own. There the command asks you to add `--without-workspaces`.

A file that a nano is writing during the backup may be half written in it. If that matters, wait until your nanos are done.

## Restore

On a new machine, put `compose.yaml`, your `.env` and the backup in one folder. Stop the old Nanocrew first if it's still running, or both will do your nanos' work. Then:

```sh
docker compose run --rm --no-TTY nanocrew nanocrew restore - < nanocrew-0.1.0-20270101-080000.tar
docker compose up --detach --wait
```

A nano that was working when you made the backup starts on that task again.

Everything is unpacked and checked before anything changes, so you need free space for the backup twice. A backup that's damaged, that has files Nanocrew wouldn't have put there, or that's from a newer version is refused. Still, restore only your own: a backup decides who can log in, and what your nanos do.

### Over an install that has data

Nanocrew doesn't restore over data. `--replace` deletes what's there, so make a backup of that first. Then stop the server and restore. One in Nanocrew's own folder can be named directly:

```sh
docker compose stop nanocrew
docker compose run --rm nanocrew nanocrew restore --replace storage/backups/nanocrew-0.1.0-20270101-080000.tar
docker compose up --detach --wait
```

Nanos you created after the backup are gone then, but the volumes with their files aren't. The command lists them, so you can delete them yourself.

If it stops halfway, run it again with `--replace`. Don't start Nanocrew in between.

### If the key doesn't match

If you set `APP_KEY` yourself and it isn't the backup's, nothing is restored. Take it out of `.env` to use the backup's key, or read that with `tar --extract --to-stdout --file nanocrew-….tar app.key`.

## Without Docker Compose

When you run Nanocrew [from source](../README.md#develop), the commands are `cargo run --release -- backup` and `cargo run --release -- restore FILE`. Set `APP_KEY` in `.env` to the backup's before you restore.
