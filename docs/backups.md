# Back up and restore

## Back up

```sh
docker compose exec nanocrew nanocrew backup
```

This saves one file and prints where it is. Nanocrew can keep running. In the file are:

- the database, as it was at one moment, with your chats and your nanos' pages, their versions and pictures
- the files you sent to nanos
- the key that saved API keys are encrypted with
- each nano's own files, from `/workspace`, when nanos have their computers on the same machine. If they're in another place, the command makes you say `--without-workspaces`.

> [!WARNING]
> Whoever has this file has your key, your API keys and everything you told your nanos. Only its owner can read it, so keep it that way wherever you copy it, and encrypt it before it goes to a service you don't run.

It's saved in the same volume as Nanocrew's data, so copy it off the machine:

```sh
docker compose cp nanocrew:/app/storage/backups/nanocrew-0.1.0-20270101-080000.tar .
```

The command says how big it is, and what all of them take up. It refuses when there isn't enough room, and never replaces an older one. Old backups aren't deleted for you. `docker compose exec nanocrew ls -lh storage/backups` lists them, and `docker compose exec nanocrew rm storage/backups/FILE` deletes one. A backup that was killed leaves a copy of the database in a folder called `.unfinished-…`, which the next one into the same folder deletes.

Not in the file:

- Your `.env`. Keep a copy of it too.
- Anything a nano installed outside `/workspace`.
- What nanos' browsers are signed in to. A nano that gets a new computer from a restore has to sign in again.
- Nanos' own files, if their computers are in another place, like [on Railway](#on-railway).

A file that a nano is writing during the backup may be half written in it. If that matters, wait until your nanos are done.

## Restore

On a new machine, put `compose.yaml`, your `.env` and the backup in one folder. If you build Nanocrew from source, that's a copy of the repository, at the same commit or a newer one, and `docker compose build` comes first. Stop the old Nanocrew first if it's still running, or both will do your nanos' work. Then:

```sh
docker compose run --rm -T nanocrew nanocrew restore - < nanocrew-0.1.0-20270101-080000.tar
docker compose up --detach --wait
```

Everything is unpacked and checked before anything changes, so you need free space for the backup twice. A backup that's damaged, or has files Nanocrew wouldn't have put there, is refused. Still, restore only your own: a backup decides who can log in, and what your nanos do.

Links to pages come back as they were too. If you stopped sharing a page after the backup, its old link works again, so turn it off once more.

A backup from an older version works too. Its database is updated when Nanocrew starts. One from a newer version is refused.

### The new machine takes over

It has the same key and the same connections, so it goes on where the backup was made: routines run on schedule, webhooks work once your domain points there, and a nano that was busy starts on that task again. If the old Nanocrew still runs, both do all of that, with the same accounts.

To look around first, add `--pause-routines` to `restore`. It switches every routine off, and you turn on the ones you want. Work that wasn't finished still goes on.

A Telegram bot should also only be used by one, or each misses some of your messages. Only one Nanocrew can use a ChatGPT sign-in, because it changes whenever it's used. If nanos can't use it after a restore, sign in again in Settings, under Models.

### Over an install that has data

Nanocrew doesn't restore over data. `--replace` deletes what's there, so make a backup of that first. Then stop the server and restore. One in Nanocrew's own folder can be named directly:

```sh
docker compose stop nanocrew
docker compose run --rm nanocrew nanocrew restore --replace storage/backups/nanocrew-0.1.0-20270101-080000.tar
docker compose up --detach --wait
```

Nanos you created after the backup are gone then, but their computers aren't. The command lists those, so you can delete them yourself. The replaced computers are deleted, and with them what their browsers were signed in to. Those in another place stay, and the command lists the ones Nanocrew forgets, because you may go on paying for them.

> [!WARNING]
> Nanocrew only looks for other databases in the same folder. If you copied this install, or keep an old database elsewhere, their nanos lose their files too.

This also works when the database is damaged. The damaged one is kept beside the new one, as `database.sqlite.damaged-…`, and so is its key. Nanocrew can't tell then which computers its nanos had, so it leaves them all alone and says how to find them. As long as the damaged one is there, later restores keep the computers they replace too, and name them.

### If it's cut off

You have either everything from before or everything from the backup, never a mix. Nanocrew doesn't start while a restore runs. After one that was killed, it starts with whichever is in place.

Restore again if it didn't get that far. What was left behind is in `storage/app`: a folder called `.unfinished-…`, `.restoring` or `.replaced-…`, which can hold a copy of your data. There can also be volumes for the nanos it was unpacking. The next restore removes all of it, and Nanocrew already deletes the copy in `.unfinished-…` when it starts. Don't delete the folders yourself: they say which volumes to remove, and `.restoring` can hold the key. If you ever have to move that key yourself, rename the `app.key` that's there first, so it isn't overwritten.

A restore never deletes a key. If the backup brings another one, yours is kept as `app.key.old-…` in `storage/app`. Without it, nothing that was encrypted before can be read, so keep it as long as you have older backups or a damaged database from then.

If `restore` says the key isn't in place, saved keys can't be read yet. Start Nanocrew again, which tries once more, or move the file as it says.

If the backup is in place but something it replaced couldn't be deleted, `restore` says so, with the commands to delete it. The next restore tries again.

### If the key doesn't match

If you set `APP_KEY` yourself and it isn't the backup's, nothing is restored. Take it out of `.env` to use the backup's key, or read that with `tar --extract --to-stdout --file nanocrew-….tar app.key`.

## On Railway

### Railway's own backups

Start here, because it needs no commands. Railway can [back up the volume](https://docs.railway.com/volumes/backups), which holds the database, the files you sent and the key. In the service, open the Backups tab and turn on a schedule. Nothing is scheduled until you do. Daily backups are kept for 6 days, weekly ones for 27 and monthly ones for 89, and you can also make one by hand before you deploy a new version. Railway bills them like volume storage. It keeps up to 10 made by hand, and refuses to make one by hand of more than half the volume's size.

To go back, choose Restore on a backup in that tab, and deploy the change Railway prepares. The old volume stays in your project, no longer connected to the service, with any backups newer than the one you restored. It's billed until you delete it, so do that once everything works.

> [!WARNING]
> Don't use "Restore into new service" while Nanocrew runs. The copy gets the same variables, so you'd have two that both do your nanos' work, on the same computers.

What they don't cover:

- Nanos' own files, because each nano's are in a sandbox of its own, not on the volume.
- Losing the project or your Railway account. The backups are in there too, and wiping the volume deletes them.
- Your variables. Keep a copy of `APP_KEY` if you set it yourself.

### A copy of your own

To have one outside Railway, you need the [Railway CLI](https://docs.railway.com/cli), linked to your project and Nanocrew's service, and an SSH key that's [registered with Railway](https://docs.railway.com/cli/ssh). The first `railway ssh` offers to register one.

These commands need to run as root and see your service's variables, and Railway's docs don't say whether they do. So run `railway ssh` once and check: `id -u` should print 0. If you set `APP_KEY` yourself, `printenv APP_KEY | wc -c` should print more than 0. Otherwise the backup would hold another key than the one you use.

Make a backup while Nanocrew runs, and download it from the volume:

```sh
railway ssh -- /app/start.sh backup --without-workspaces
railway volume files download /backups/nanocrew-0.1.0-20270101-080000.tar ./nanocrew-0.1.0-20270101-080000.tar
```

The command prints the file's name. It makes you say `--without-workspaces`, because it can't pack nanos' own files here. Download what matters from the nano's computer in Nanocrew.

It's saved on the volume Nanocrew works on, so delete it there once you have it:

```sh
railway ssh -- rm /app/storage/backups/nanocrew-0.1.0-20270101-080000.tar
```

### Restore your own copy

The server has to be off while the service runs:

1. In the service's settings, set the custom start command to `sleep infinity`, take out the health check path, and deploy.
2. Upload the backup if it isn't on the volume, and restore it:

    ```sh
    railway volume files upload ./nanocrew-0.1.0-20270101-080000.tar /backups/nanocrew-0.1.0-20270101-080000.tar
    railway ssh -- /app/start.sh restore --replace --without-workspaces storage/backups/nanocrew-0.1.0-20270101-080000.tar
    ```

3. Remove the start command, put the health check path `/up` back, and deploy again. To go back a version, deploy that version's commit instead.

Nanos keep the sandboxes they have, with the files that are in them now.

On a new, empty volume, leave `--replace` out. Nanos then start with empty computers, so a copy never touches the original's. If the old Nanocrew is gone for good and this one takes its place in the same Railway project, add `--keep-computers`, and they go on with the sandboxes they had.

## Without Docker Compose

When you run Nanocrew [from source](../README.md#develop), the commands are `cargo run --release -- backup` and `cargo run --release -- restore FILE`. Set `APP_KEY` in `.env` to the backup's before you restore.
