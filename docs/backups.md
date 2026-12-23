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
- On Railway, nanos' own files. See [below](#on-railway).

A file that a nano is writing during the backup may be half written in it. If that matters, wait until your nanos are done.

## Restore

On a new machine, put `compose.yaml`, your `.env` and the backup in one folder. Stop the old Nanocrew first if it's still running, or both will do your nanos' work. Then:

```sh
docker compose run --rm --no-TTY nanocrew nanocrew restore - < nanocrew-0.1.0-20270101-080000.tar
docker compose up --detach --wait
```

Everything is unpacked and checked before anything changes, so you need free space for the backup twice. A backup that's damaged, or has files Nanocrew wouldn't have put there, is refused. Still, restore only your own: a backup decides who can log in, and what your nanos do.

A backup from an older version works too. Its database is updated when Nanocrew starts. One from a newer version is refused.

### The new machine takes over

It has the same key and the same connections, so it goes on where the backup was made: routines run on schedule, webhooks work once your domain points there, and a nano that was busy starts on that task again. If the old Nanocrew still runs, both do all of that, with the same accounts.

To look around first, add `--pause-routines` to `restore`. It switches every routine off, and you turn on the ones you want. Work that wasn't finished still goes on.

Only one Nanocrew can use a ChatGPT sign-in, because it changes whenever it's used. If nanos can't use it after a restore, sign in again in Settings, under Models.

### Over an install that has data

Nanocrew doesn't restore over data. `--replace` deletes what's there, so make a backup of that first. Then stop the server and restore. One in Nanocrew's own folder can be named directly:

```sh
docker compose stop nanocrew
docker compose run --rm nanocrew nanocrew restore --replace storage/backups/nanocrew-0.1.0-20270101-080000.tar
docker compose up --detach --wait
```

Nanos you created after the backup are gone then, but the volumes with their files aren't. The command lists them, so you can delete them yourself.

### If it's cut off

You have either everything from before or everything from the backup, never a mix. Nanocrew doesn't start while a restore runs. After one that was killed, it starts with whichever is in place.

What a killed restore leaves behind only takes up space: a folder called `.unfinished-…` or `.restoring` in `storage/app`, and volumes for the nanos it was unpacking. The next restore removes them. Don't delete the folders yourself: they say which volumes to remove, and `.restoring` can hold the key.

### If the key doesn't match

If you set `APP_KEY` yourself and it isn't the backup's, nothing is restored. Take it out of `.env` to use the backup's key, or read that with `tar --extract --to-stdout --file nanocrew-….tar app.key`.

## On Railway

You need the [Railway CLI](https://docs.railway.com/cli), linked to your project and Nanocrew's service. Make a backup, and download it from the volume:

```sh
railway ssh -- /app/start.sh backup --without-workspaces
railway volume files download /backups/nanocrew-0.1.0-20270101-080000.tar ./nanocrew-0.1.0-20270101-080000.tar
```

It has the database, the files you sent and the key. It doesn't have nanos' own files, because each nano's are on a machine of its own, and Nanocrew can't pack those yet. That's why it makes you say `--without-workspaces`. Download what matters from the nano's computer in Nanocrew.

Make one before you deploy a new version, because that updates the database. The volume has to have room for it. Delete old ones there, or they fill it.

To restore one, the server has to be off while the service runs:

1. In the service's settings, set the custom start command to `sleep infinity`, and deploy.
2. Upload the backup if it isn't on the volume, and restore it:

    ```sh
    railway volume files upload ./nanocrew-0.1.0-20270101-080000.tar /backups/nanocrew-0.1.0-20270101-080000.tar
    railway ssh -- /app/start.sh restore --replace --without-workspaces storage/backups/nanocrew-0.1.0-20270101-080000.tar
    ```

3. Remove the start command, and deploy again. To go back a version, deploy that version's commit instead.

In the same project, nanos keep the sandboxes they had, with the files that are in them now. Elsewhere they start with empty computers.

## Without Docker Compose

When you run Nanocrew [from source](../README.md#develop), the commands are `cargo run --release -- backup` and `cargo run --release -- restore FILE`. Set `APP_KEY` in `.env` to the backup's before you restore.
