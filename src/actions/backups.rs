//! One file with everything an install has: its database, uploads, key and the nanos' own files.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use laravel::config::database::ConnectionConfig;
use laravel::db::{self, Connection, DatabaseManager};
use laravel::time::Dates;
use laravel::{Error, storage, task};

use crate::actions::nanos;
use crate::services::archive::{self, About, DATABASE, KEY, UPLOADS};
use crate::services::sandbox::{Sandbox, Workspaces};
use crate::services::server_lock;

/// Where `docker/start.sh` keeps the key it made.
const KEY_FILE: &str = "app/app.key";

/// Backups and restores are put together in folders that start like this.
const UNFINISHED: &str = ".unfinished-";

/// Where a restore's database and key wait to be moved. `docker/start.sh` knows this name.
const READY: &str = ".restoring";

/// The names of the volumes a restore makes, and of those it replaces.
const VOLUMES: &str = "volumes";

/// Longer than any of them takes, so an older one was cut off.
const ABANDONED: Duration = Duration::from_hours(24);

pub struct Backup {
    pub path: PathBuf,
    pub bytes: u64,
    pub workspaces: usize,
    /// Every backup in the same folder, this one too.
    pub all_bytes: u64,
    /// What the owner should know about what isn't in it.
    pub warnings: Vec<String>,
}

pub struct Restored {
    pub version: String,
    pub workspaces: usize,
    pub warnings: Vec<String>,
}

pub struct Restore {
    /// Delete what this install has.
    pub replace: bool,
    /// Leave the nanos' own files out.
    pub without_workspaces: bool,
    /// The old install is gone, so nanos go on with the computers it had.
    pub keep_computers: bool,
    pub max_bytes: u64,
    /// Switch every routine off, for when the old install goes on.
    pub pause_routines: bool,
}

/// Save everything to a new file in `folder`. The server can keep running.
pub async fn create(
    folder: Option<PathBuf>,
    without_workspaces: bool,
    database: &DatabaseManager,
    sandbox: &Sandbox,
) -> laravel::Result<Backup> {
    let app = &laravel::config().app;
    let key = app
        .key
        .clone()
        .ok_or_else(|| Error::msg("There's no APP_KEY to back up."))?;
    let workspaces = usable(sandbox, without_workspaces)?;
    let folder = folder.unwrap_or_else(|| app.storage_path("backups"));
    let mut warnings = Vec::new();

    if !app.previous_keys.is_empty() {
        warnings.push("APP_PREVIOUS_KEYS isn't in the backup. Keep a copy of it yourself.".to_owned());
    }

    archive::create_folder(&folder)?;
    let unfinished = Unfinished::new(&folder)?;

    let uploads = uploads_folder()?;
    let live = database_file().await?;
    let needed = {
        let database = size_of(&live)? + size_of(&beside(&live, "-wal"))?;
        let sent = files_in(&uploads)?
            .iter()
            .try_fold(0, |sum, path| Ok::<_, io::Error>(sum + size_of(path)?))?;

        // The database is copied first, and then goes into the backup too...
        2 * database + sent
    };
    make_sure_of_room(&folder, needed)?;

    // Before the files, because a message's files are on disk before its row is saved...
    let copy = unfinished.0.join(DATABASE);
    let target = copy.to_string_lossy().into_owned();
    db::query!("VACUUM INTO {target}").statement().await?;

    let contents = Contents::read(&open(database, &copy, "ro")?).await?;
    let about = About::new(workspaces.is_some());
    let name = format!(
        "nanocrew-{}-{}.tar",
        about.version,
        laravel::now().format("%Y%m%d-%H%M%S")
    );

    task::spawn_blocking(move || {
        let part = unfinished.0.join("backup.tar");
        let out = Careful {
            file: archive::create_file(&part)?,
            folder: folder.clone(),
            unchecked: 0,
        };
        let mut tar = archive::Writer::new(out, &about)?;

        tar.add(KEY, |out| out.write_all(key.as_bytes()))?;
        tar.add(DATABASE, |out| io::copy(&mut File::open(&copy)?, out))?;

        let mut saved = BTreeSet::new();

        for path in files_in(&uploads)? {
            let name = inside(&uploads, &path);

            if !archive::is_allowed(&name) {
                warnings.push(format!("{name:?} was left out, because Nanocrew didn't make it."));
                continue;
            }

            // Its nano may have been deleted a moment ago...
            let mut file = match File::open(&path) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                file => file?,
            };
            tar.add(&name, |out| io::copy(&mut file, out))?;
            saved.insert(name);
        }

        let missing = contents.uploads.iter().filter(|path| !saved.contains(*path)).count();

        if missing > 0 {
            warnings.push(format!(
                "{missing} sent files are missing on disk, or were deleted while this ran."
            ));
        }

        let mut packed = 0;

        if let Some(workspaces) = workspaces {
            for sandbox in contents.nanos.keys() {
                if workspaces.exists(sandbox)? {
                    tar.add(&archive::workspace(sandbox), |out| workspaces.pack(sandbox, out))?;
                    packed += 1;
                }
            }
        } else {
            warnings.push("The nanos' own files aren't in this backup.".to_owned());
        }

        let file = tar.finish()?.file;
        file.sync_all()?;

        let bytes = file.metadata()?.len();
        let path = folder.join(name);

        // Unlike a rename, this never takes the place of another backup...
        fs::hard_link(&part, &path).map_err(|error| match error.kind() {
            io::ErrorKind::AlreadyExists => Error::msg("Another backup was made this very second. Try again."),
            _ => error.into(),
        })?;
        File::open(&folder)?.sync_all()?;

        Ok(Backup {
            path,
            bytes,
            all_bytes: size_of_backups(&folder)?,
            workspaces: packed,
            warnings,
        })
    })
    .await?
}

/// Put a backup in place of what this install has. No server may be running.
///
/// Everything is unpacked and checked beside the live data first, and the nanos' files go into new
/// volumes. The database names those, so the one step that swaps it switches everything over. Killed
/// before that, the old data is still there, and after it, the new. Either way `clear_leftovers`
/// knows what to remove the next time.
pub async fn restore(
    source: impl Read + Send + 'static,
    options: Restore,
    database: &DatabaseManager,
    sandbox: &Sandbox,
) -> laravel::Result<Restored> {
    let live = database_file().await?;
    let _lock = server_lock::hold_for_restore(&live)?;
    let home = live.parent().unwrap_or(Path::new(".")).to_path_buf();
    let uploads = uploads_folder()?;
    let key_file = laravel::config().app.storage_path(KEY_FILE);
    let own = Contents::read(&db::default_connection()?).await?;

    if !options.replace && (own.has_users || !files_in(&uploads)?.is_empty()) {
        return Err(Error::msg(
            "This install has data already. Nothing was changed. To delete what's here and put the backup in its \
             place, add --replace.",
        ));
    }

    // Nothing else restores here now, so any that are left were killed...
    clear_leftovers(&home, sandbox.workspaces(), own.sandboxes()).await?;

    let unfinished = Unfinished::new(&home)?;
    let staged = unfinished.0.join("backup");
    let max_bytes = options.max_bytes;

    let (about, staged) = task::spawn_blocking(move || -> laravel::Result<_> {
        archive::create_folder(&staged)?;
        let about = archive::unpack(source, &staged, max_bytes)?;

        Ok((about, staged))
    })
    .await??;

    for needed in [DATABASE, KEY] {
        if !staged.join(needed).is_file() {
            return Err(Error::msg(format!("This backup has no {needed}.")));
        }
    }

    let new_database = staged.join(DATABASE);
    let contents = check_database(&open(database, &new_database, "rw")?, &about).await?;
    let new_key = new_key(&fs::read_to_string(staged.join(KEY))?, &key_file)?;
    let packed: BTreeSet<String> = files_in(&staged.join("workspaces"))?
        .iter()
        .filter_map(|path| Some(path.file_name()?.to_str()?.strip_suffix(".tar")?.to_owned()))
        .collect();

    if let Some(stranger) = packed.iter().find(|name| !contents.nanos.contains_key(*name)) {
        return Err(Error::msg(format!(
            "This backup has files for {stranger}, but no such nano."
        )));
    }

    let mut warnings = Vec::new();
    let without_workspaces = options.without_workspaces || !about.workspaces;
    // An empty machine without Docker can still take a backup that has nothing for it...
    let workspaces = usable(sandbox, without_workspaces || (packed.is_empty() && !options.replace))?;

    if without_workspaces {
        warnings.push("The nanos' own files weren't restored.".to_owned());

        if !options.replace && !options.keep_computers {
            warnings.push(
                "The nanos start with empty computers. If the old install is gone and theirs are still there, like in \
                 the same Railway project, restore once more with --replace --keep-computers."
                    .to_owned(),
            );
        }
    }

    // Every nano gets new names for its files, so it never shares them with whatever the backup was made
    // of, which may be on this machine too. Only without the files, a nano that's still here keeps them...
    let keeps_files = options.replace && without_workspaces;
    let keeps_names = options.keep_computers && without_workspaces;
    let new_names: BTreeMap<String, String> = contents
        .nanos
        .iter()
        .map(|(old, nano)| {
            let current = own.nanos.iter().find(|(_, own)| keeps_files && *own == nano);
            let new = match current {
                _ if keeps_names => old.clone(),
                Some((name, _)) => name.clone(),
                None => nanos::new_sandbox(),
            };

            (old.clone(), new)
        })
        .collect();
    let leftovers = match (keeps_names, keeps_files) {
        (true, _) => contents.leftovers.clone(),
        (_, true) => own.leftovers.clone(),
        _ => BTreeSet::new(),
    };

    adjust(
        &open(database, &new_database, "rw")?,
        &new_names,
        &leftovers,
        options.pause_routines,
    )
    .await?;

    // These stay, in case someone still wants them...
    let strangers: Vec<String> = own
        .nanos
        .iter()
        .filter(|(_, nano)| !contents.nanos.values().any(|known| known == *nano))
        .map(|(name, _)| name.clone())
        .collect();

    if workspaces.is_some() {
        // Only this install's own. Names in the backup could be those of another install...
        let replaced = own.sandboxes().into_iter().filter(|name| !strangers.contains(name));
        let volumes: Vec<String> = new_names.values().cloned().chain(replaced).collect();
        fs::write(unfinished.0.join(VOLUMES), volumes.join("\n"))?;
    }

    if !strangers.is_empty() {
        warnings.push(format!(
            "These computers belong to nanos that aren't in the backup. Once you're sure, delete them with \
             `docker volume rm`, or in your Railway project: {}",
            strangers.join(" ")
        ));
    }

    let restored = workspaces.as_ref().map_or(0, |_| packed.len());

    let switched = async {
        if let Some(workspaces) = workspaces {
            let staged = staged.clone();

            task::spawn_blocking(move || -> laravel::Result<()> {
                for (old, new) in new_names.iter().filter(|(old, _)| packed.contains(*old)) {
                    workspaces.unpack(new, File::open(staged.join(archive::workspace(old)))?)?;
                }

                Ok(())
            })
            .await??;
        }

        // Only more files, whose names are never used twice. The server's own sweep removes them if the
        // database never gets here...
        add_files(&staged.join(UPLOADS), &uploads)?;

        swap(&live, &new_database, new_key.as_deref(), &key_file).await
    }
    .await;

    // Whichever database is in place now says what's still needed...
    let now = Contents::read(&open(database, &live, "ro")?).await?;
    unfinished.keep();
    let cleared = clear_leftovers(&home, sandbox.workspaces(), now.sandboxes()).await;
    switched?;

    // The backup is in place by now, so nothing from here on is a reason to call it failed...
    if let Err(error) = cleared {
        warnings.push(format!(
            "The backup is in place, but cleaning up after it failed. {error}"
        ));
        warnings.extend(left_behind(&home, &now.sandboxes()));
    }

    if let Err(error) = remove_old_files(&uploads, &now) {
        warnings.push(format!(
            "The backup is in place, but files sent to the replaced nanos may still be in {}. The server removes them \
             later. {error}",
            uploads.display()
        ));
    }

    Ok(Restored {
        version: about.version,
        workspaces: restored,
        warnings,
    })
}

/// What a backup always leaves free. The server is still writing to the same disk.
const SPARE: u64 = 50_000_000;

/// How much is written between two looks at the free space.
const STRIDE: u64 = 8_000_000;

fn make_sure_of_room(folder: &Path, needed: u64) -> laravel::Result<()> {
    let free = free_space(folder)?;

    if free >= needed.saturating_add(SPARE) {
        return Ok(());
    }

    Err(Error::msg(format!(
        "There isn't enough room for a backup in {}. It needs at least {} MB, and {} MB are free. The backups already \
         there take up {} MB, so delete the ones you've copied somewhere else.",
        folder.display(),
        megabytes(needed.saturating_add(SPARE)),
        free / 1_000_000,
        megabytes(size_of_backups(folder)?)
    )))
}

fn free_space(folder: &Path) -> io::Result<u64> {
    let disk = rustix::fs::statvfs(folder)?;

    Ok(disk.f_bavail.saturating_mul(disk.f_frsize))
}

pub fn megabytes(bytes: u64) -> u64 {
    bytes.div_ceil(1_000_000)
}

/// Nothing for a file that isn't there.
fn size_of(path: &Path) -> io::Result<u64> {
    match fs::metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(0),
        found => Ok(found?.len()),
    }
}

fn size_of_backups(folder: &Path) -> io::Result<u64> {
    let mut sum = 0;

    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();

        if name.starts_with("nanocrew-") && name.ends_with(".tar") {
            sum += size_of(&entry.path())?;
        }
    }

    Ok(sum)
}

/// Stops before the disk is full, because nobody knows how big the nanos' files are before they're
/// packed.
struct Careful {
    file: File,
    folder: PathBuf,
    unchecked: u64,
}

impl Write for Careful {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.unchecked >= STRIDE {
            self.unchecked = 0;
            make_sure_of_room(&self.folder, STRIDE).map_err(io::Error::other)?;
        }

        let written = self.file.write(bytes)?;
        self.unchecked += written as u64;

        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

impl Seek for Careful {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.file.seek(to)
    }
}

fn add_files(from: &Path, to: &Path) -> laravel::Result<()> {
    for path in files_in(from)? {
        let target = to.join(path.strip_prefix(from).unwrap_or(&path));

        if let Some(parent) = target.parent() {
            archive::create_folder(parent)?;
        }

        fs::rename(&path, target)?;
    }

    Ok(())
}

/// Remove what restores left beside the database, with the volumes they made or replaced. The ones
/// in `used` stay.
async fn clear_leftovers(home: &Path, workspaces: Option<Workspaces>, used: BTreeSet<String>) -> laravel::Result<()> {
    let home = home.to_path_buf();

    task::spawn_blocking(move || {
        for folder in leftovers_in(&home)? {
            for volume in volumes_of(&folder, &used) {
                if let Some(workspaces) = &workspaces {
                    workspaces.remove(&volume)?;
                }
            }

            fs::remove_dir_all(folder)?;
        }

        Ok(())
    })
    .await?
}

/// The folders restores left beside the database.
fn leftovers_in(home: &Path) -> io::Result<Vec<PathBuf>> {
    let mut folders = Vec::new();

    for entry in fs::read_dir(home)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();

        if name.starts_with(UNFINISHED) || name == READY {
            folders.push(entry.path());
        }
    }

    Ok(folders)
}

/// The volumes a restore made or replaced, without those in `used`.
fn volumes_of(folder: &Path, used: &BTreeSet<String>) -> Vec<String> {
    fs::read_to_string(folder.join(VOLUMES))
        .unwrap_or_default()
        .lines()
        .filter(|name| is_sandbox(name) && !used.contains(*name))
        .map(str::to_owned)
        .collect()
}

/// What to tell the owner when those couldn't all be removed.
fn left_behind(home: &Path, used: &BTreeSet<String>) -> Option<String> {
    let folders = leftovers_in(home).ok().filter(|folders| !folders.is_empty())?;
    let volumes: Vec<String> = folders.iter().flat_map(|folder| volumes_of(folder, used)).collect();
    let folders: Vec<String> = folders.iter().map(|folder| folder.display().to_string()).collect();
    let mut said = "The next restore removes what's left. To do it yourself:".to_owned();

    if !volumes.is_empty() {
        let names = volumes.join(" ");
        said.push_str(&format!(
            " the replaced nanos' files are in Docker volumes, so run `docker rm --force {names}` and `docker volume \
             rm --force {names}`. Then"
        ));
    }

    said.push_str(&format!(
        " delete {}, which can hold a copy of your data.",
        folders.join(" and ")
    ));

    Some(said)
}

fn remove_old_files(uploads: &Path, now: &Contents) -> io::Result<()> {
    for path in files_in(uploads)? {
        if !now.uploads.contains(&inside(uploads, &path)) {
            fs::remove_file(path)?;
        }
    }

    Ok(())
}

/// Make a database from a backup fit this install.
async fn adjust(
    database: &Connection,
    new_names: &BTreeMap<String, String>,
    leftovers: &BTreeSet<String>,
    pause_routines: bool,
) -> laravel::Result<()> {
    for (old, new) in new_names {
        db::query!(database, "UPDATE nanos SET sandbox = {new} WHERE sandbox = {old}")
            .update()
            .await?;
    }

    // What's still to be deleted is this install's, not the backup's...
    if has_table(database, "leftover_computers").await? {
        database.query("DELETE FROM leftover_computers").delete().await?;

        for sandbox in leftovers {
            db::query!(database, "INSERT INTO leftover_computers (sandbox) VALUES ({sandbox})")
                .statement()
                .await?;
        }
    }

    if pause_routines {
        database
            .query("UPDATE routines SET active = 0, next_run_at = NULL")
            .update()
            .await?;
    }

    Ok(())
}

/// What an install's database says it has besides the database.
struct Contents {
    has_users: bool,
    /// Where each nano's files are, and which nano it is, however often a restore renamed those.
    nanos: BTreeMap<String, String>,
    /// Computers of deleted nanos that are still to be removed.
    leftovers: BTreeSet<String>,
    /// The sent files, as paths in a backup.
    uploads: BTreeSet<String>,
    migrations: Vec<String>,
}

impl Contents {
    fn sandboxes(&self) -> BTreeSet<String> {
        self.nanos.keys().chain(&self.leftovers).cloned().collect()
    }

    async fn read(database: &Connection) -> laravel::Result<Self> {
        let tables = names(database, "SELECT name FROM sqlite_master WHERE type = 'table'").await?;
        let has = |table: &str| tables.iter().any(|name| name == table);

        let mut contents = Self {
            has_users: false,
            nanos: BTreeMap::new(),
            leftovers: BTreeSet::new(),
            uploads: BTreeSet::new(),
            migrations: Vec::new(),
        };

        if has("users") {
            contents.has_users = !names(database, "SELECT email FROM users LIMIT 1").await?.is_empty();
        }
        if has("nanos") {
            let rows = database
                .query("SELECT sandbox, id || ' ' || created_at FROM nanos")
                .select()
                .await?;

            for row in rows {
                contents.nanos.insert(row.try_get(0)?, row.try_get(1)?);
            }
        }
        if has("leftover_computers") {
            contents
                .leftovers
                .extend(names(database, "SELECT sandbox FROM leftover_computers").await?);
        }
        if has("uploads") {
            contents
                .uploads
                .extend(names(database, "SELECT path FROM uploads").await?);
        }
        if has("migrations") {
            contents.migrations = names(database, "SELECT migration FROM migrations").await?;
        }

        // Docker gets these, and there "/" would mean the whole machine...
        match contents.sandboxes().iter().find(|name| !is_sandbox(name)) {
            Some(name) => Err(Error::msg(format!(
                "The database has a nano whose computer is called {name:?}. Nanocrew never names one like that."
            ))),
            None => Ok(contents),
        }
    }
}

async fn has_table(database: &Connection, table: &str) -> laravel::Result<bool> {
    let tables = names(database, "SELECT name FROM sqlite_master WHERE type = 'table'").await?;

    Ok(tables.iter().any(|name| name == table))
}

/// The first column of every row.
async fn names(database: &Connection, sql: &'static str) -> laravel::Result<Vec<String>> {
    let rows = database.query(sql).select().await?;

    rows.iter().map(|row| row.try_get(0)).collect()
}

/// Whether `nanos::new_sandbox` could have made it.
fn is_sandbox(name: &str) -> bool {
    name.strip_prefix("nanocrew-")
        .is_some_and(|id| id.len() == 36 && id.chars().all(|char| char.is_ascii_hexdigit() || char == '-'))
}

async fn check_database(database: &Connection, about: &About) -> laravel::Result<Contents> {
    let health: Option<String> = db::query!(database, "PRAGMA integrity_check(1)").scalar().await?;

    if health.as_deref() != Some("ok") {
        return Err(Error::msg("The database in this backup is damaged."));
    }

    let contents = Contents::read(database).await?;
    let known: BTreeSet<&str> = env!("NANOCREW_MIGRATIONS").split(',').collect();

    if contents.migrations.is_empty() {
        return Err(Error::msg("The database in this backup isn't Nanocrew's."));
    }

    if contents.migrations.iter().any(|name| !known.contains(name.as_str())) {
        return Err(Error::msg(format!(
            "This backup is from a newer Nanocrew, {:?}. This one is {}. Restore it with that version or a later one.",
            about.version,
            env!("CARGO_PKG_VERSION")
        )));
    }

    Ok(contents)
}

/// The key to save, if this install doesn't use the backup's yet.
fn new_key(backup: &str, key_file: &Path) -> laravel::Result<Option<String>> {
    let backup = backup.trim();
    let current = laravel::config().app.key.clone().unwrap_or_default();

    if current.trim() == backup {
        return Ok(None);
    }

    if !fs::read_to_string(key_file).is_ok_and(|saved| saved.trim() == current.trim()) {
        return Err(Error::msg(
            "APP_KEY is set to another key than the backup's, so nothing it encrypted could be read. Set APP_KEY \
             to the one in the backup's `app.key`. In Docker you can also remove APP_KEY from your settings, and \
             the backup's is used from then on.",
        ));
    }

    Ok(Some(format!("{backup}\n")))
}

/// Replace the database in one step, and the key right after. `docker/start.sh` puts the key in place
/// if this is killed in between.
async fn swap(live: &Path, database: &Path, key: Option<&str>, key_file: &Path) -> laravel::Result<()> {
    // Changes that are still in the log beside it would be mixed into the new database...
    db::query!("PRAGMA wal_checkpoint(TRUNCATE)").statement().await?;

    let log = beside(live, "-wal");

    if fs::metadata(&log).is_ok_and(|log| log.len() > 0) {
        return Err(Error::msg(
            "Something else is using the database. Stop it, and try again. Nothing was changed.",
        ));
    }

    let home = live.parent().unwrap_or(Path::new("."));
    let ready = home.join(READY);
    archive::create_folder(&ready)?;
    // The key goes in second. Without the database, it means that one is in place...
    fs::rename(database, ready.join(DATABASE))?;

    if let Some(key) = key {
        let mut file = archive::create_file(&ready.join(KEY))?;
        file.write_all(key.as_bytes())?;
        file.sync_all()?;
    }

    File::open(&ready)?.sync_all()?;

    for ending in ["-wal", "-shm", "-journal"] {
        remove_if_there(&beside(live, ending))?;
    }

    fs::rename(ready.join(DATABASE), live)?;
    File::open(home)?.sync_all()?;

    if key.is_some() {
        fs::rename(ready.join(KEY), key_file)?;
    }

    Ok(())
}

fn beside(database: &Path, ending: &str) -> PathBuf {
    let mut path = database.as_os_str().to_owned();
    path.push(ending);

    path.into()
}

fn remove_if_there(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

async fn database_file() -> laravel::Result<PathBuf> {
    db::query!("SELECT file FROM pragma_database_list WHERE name = 'main'")
        .scalar::<String>()
        .await?
        .filter(|file| !file.is_empty())
        .map(PathBuf::from)
        .ok_or_else(|| Error::msg("The database isn't in a file, so there's nowhere to restore one to."))
}

fn open(database: &DatabaseManager, path: &Path, mode: &str) -> laravel::Result<Connection> {
    // Without a log beside it, everything is in the one file, which is all that's ever moved. Only
    // options come after a `?`...
    let path = path
        .to_string_lossy()
        .replace('%', "%25")
        .replace('?', "%3f")
        .replace('#', "%23");

    database.connect(ConnectionConfig::new(format!(
        "sqlite://{path}?mode={mode}&journal_mode=delete"
    )))
}

fn uploads_folder() -> laravel::Result<PathBuf> {
    storage::disk("local")?
        .path(UPLOADS)?
        .ok_or_else(|| Error::msg("Uploads aren't on this machine, so back them up where they are."))
}

fn usable(sandbox: &Sandbox, without_workspaces: bool) -> laravel::Result<Option<Workspaces>> {
    if without_workspaces {
        return Ok(None);
    }

    sandbox.workspaces().map(Some).ok_or_else(|| {
        Error::msg(
            "On Railway every nano's files are on a machine of its own, which this can't reach. To go on without \
             their files, add --without-workspaces.",
        )
    })
}

/// Every plain file under a folder, which may not be there. Links aren't followed.
fn files_in(folder: &Path) -> io::Result<Vec<PathBuf>> {
    let mut files = Vec::new();
    let mut folders = vec![folder.to_path_buf()];

    while let Some(folder) = folders.pop() {
        let entries = match fs::read_dir(&folder) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            entries => entries?,
        };

        for entry in entries {
            let entry = entry?;
            let kind = entry.file_type()?;

            if kind.is_dir() {
                folders.push(entry.path());
            } else if kind.is_file() {
                files.push(entry.path());
            }
        }
    }

    files.sort();

    Ok(files)
}

fn inside(uploads: &Path, path: &Path) -> String {
    let rest = path.strip_prefix(uploads).unwrap_or(path);

    format!("{UPLOADS}/{}", rest.to_string_lossy())
}

/// A private folder to work in, which goes away with everything in it.
struct Unfinished(PathBuf);

impl Unfinished {
    /// Leave the folder to `clear_leftovers`, which also looks at what's in it.
    fn keep(mut self) {
        self.0 = PathBuf::new();
    }

    fn new(folder: &Path) -> io::Result<Self> {
        for entry in fs::read_dir(folder)? {
            let entry = entry?;
            let is_abandoned = entry.file_name().to_string_lossy().starts_with(UNFINISHED)
                && entry.metadata()?.modified()?.elapsed().is_ok_and(|age| age > ABANDONED);

            // One that was killed had no chance to...
            if is_abandoned {
                fs::remove_dir_all(entry.path())?;
            }
        }

        let path = folder.join(format!("{UNFINISHED}{}", laravel::str::uuid7()));
        archive::create_folder(&path)?;

        Ok(Self(path))
    }
}

impl Drop for Unfinished {
    fn drop(&mut self) {
        if self.0.as_os_str().is_empty() {
            return;
        }

        if let Err(error) = fs::remove_dir_all(&self.0) {
            tracing::warn!(folder = %self.0.display(), %error, "couldn't clean up after a backup");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_left_behind_is_named() {
        let home = std::env::temp_dir().join(format!("nanocrew-left-{}", std::process::id()));
        let folder = home.join(format!("{UNFINISHED}one"));
        let gone = "nanocrew-01a2a084-0378-7392-bbb9-8b0d3b36f29a";
        let used = "nanocrew-01a2a084-0b40-72da-b88b-79935ac48928";
        fs::create_dir_all(&folder).expect("a folder to try it in");
        fs::write(folder.join(VOLUMES), format!("{gone}\n{used}\nsomeone-elses\n")).expect("a folder to try it in");

        let said = left_behind(&home, &BTreeSet::from([used.to_owned()])).expect("a folder is left");

        assert!(said.contains(&format!("docker volume rm --force {gone}`")), "{said}");
        assert!(said.contains(&folder.display().to_string()), "{said}");
        assert!(!said.contains(used) && !said.contains("someone-elses"), "{said}");

        fs::remove_dir_all(&folder).expect("a folder to try it in");
        assert!(left_behind(&home, &BTreeSet::new()).is_none());
        fs::remove_dir(&home).expect("a folder to try it in");
    }
}
