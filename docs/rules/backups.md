---
paths:
    - 'src/actions/{backups,backup_schedules}.rs'
    - 'src/services/{archive,backing_up,server_lock}.rs'
    - 'src/console/**'
    - 'src/models/backup.rs'
    - 'src/http/handlers/backup*.rs'
    - 'docker/start.sh'
    - 'database/migrations/**'
---

# Backups and the server lock

- Only one server process can use a database, because the runner and the feed live in memory. Only `serve` and `restore` hold the server lock (`services::server_lock`). `migrate` and `backup` work beside a running server, so they never take it. A server that starts during a restore fails at once, before it migrates.
- A backup has the database, uploads, the key and the nanos' workspaces. If you save anything anywhere else, add it to `actions::backups` and to the layout `services::archive` allows.
- An archive is a stranger's file until it's checked. A restored database only lists computers that belong to this install (`computers`), and whatever it leaves out is named to the owner.
- `backup` and `restore` never open `Sandbox`, because it reads the live database.
- A killed restore leaves the old data or the new, never a mix. Everything is staged first, in volumes with new names, and moving the database into place is the one step that switches over. Nothing opens the live database for writing before it's known to be whole.
- Whatever the old install may have done since the backup must not happen twice by itself. So what was waiting to go out is dropped or paused, and a yes that wasn't used yet doesn't count: its card comes back (`backups::adjust`).
- `docker/start.sh` finishes moving the key, and the next restore clears the leftovers. A starting server only deletes the copies in `.unfinished-…`, never a list of volumes or `.restoring`.
- A `.restoring` that has a key but no database means the backup is in place and its key isn't, so nothing deletes it. Only moving the database may leave it like that: the folder comes and goes with both in one rename.
- A computer that's replaced is only deleted once the switch has happened, and never when another database in that folder names it or can't be read. A key that gets replaced is kept beside the new one.
- Only one backup is made at a time. `backups::hold` is a lock beside the database, for the command too, and `BackingUp` says so to pages. A backup gets its name only once it's whole, and the server reads its own back first.
- A schedule only deletes files that a `BackupRun` of its own names with the same size and checksum, and only right after a new one worked.
- For as long as a nano is there, the newest backup with its files stays, and so do the newest from before the latest loss and from before the first loss on the computer it has now. `sort_out` works that out from the runs each time.
- Files were lost if a nano's volume is another one while its `Computer` row is the same. So a reset has to give it a new row, and a restore forgets every run, so the files that are there stay until someone deletes them.
- A `BackupRun` whose file isn't there is only forgotten once someone deleted that on the page, or after a year, if another one that old is still there. All there is to know about a file is saved in its run before it gets its name.
- A backup syncs what it writes as it goes, or every save would wait for all of it at the end.
