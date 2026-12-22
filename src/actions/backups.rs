//! One file with everything an install has: its database, uploads, key and the nanos' own files.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

use laravel::config::database::ConnectionConfig;
use laravel::db::{self, Connection, DatabaseManager};
use laravel::time::Dates;
use laravel::{Error, storage, task};

use crate::services::archive::{self, About, DATABASE, KEY, UPLOADS};
use crate::services::sandbox::{Sandbox, Workspaces};

/// Where `docker/start.sh` keeps the key it made.
const KEY_FILE: &str = "app/app.key";

/// Backups and restores are put together in folders that start like this.
const UNFINISHED: &str = ".unfinished-";

/// Longer than any of them takes, so an older one was cut off.
const ABANDONED: Duration = Duration::from_hours(24);

pub struct Backup {
    pub path: PathBuf,
    pub bytes: u64,
    pub workspaces: usize,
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
    pub max_bytes: u64,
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

    // Before the files, because a message's files are on disk before its row is saved...
    let copy = unfinished.0.join(DATABASE);
    let target = copy.to_string_lossy().into_owned();
    db::query!("VACUUM INTO {target}").statement().await?;

    let contents = Contents::read(&open(database, &copy)?).await?;
    let uploads = uploads_folder()?;
    let about = About::new(workspaces.is_some());
    let name = format!(
        "nanocrew-{}-{}.tar",
        about.version,
        laravel::now().format("%Y%m%d-%H%M%S")
    );

    task::spawn_blocking(move || {
        let part = unfinished.0.join("backup.tar");
        let mut tar = archive::Writer::new(archive::create_file(&part)?, &about)?;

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
            for sandbox in &contents.sandboxes {
                if workspaces.exists(sandbox)? {
                    tar.add(&archive::workspace(sandbox), |out| workspaces.pack(sandbox, out))?;
                    packed += 1;
                }
            }
        } else {
            warnings.push("The nanos' own files aren't in this backup.".to_owned());
        }

        let file = tar.finish()?;
        file.sync_all()?;

        let bytes = file.metadata()?.len();
        let path = folder.join(name);

        // Unlike a rename, this never takes the place of another backup...
        fs::hard_link(&part, &path)?;
        File::open(&folder)?.sync_all()?;

        Ok(Backup {
            path,
            bytes,
            workspaces: packed,
            warnings,
        })
    })
    .await?
}

/// Put a backup in place of what this install has. No server may be running.
///
/// Everything is unpacked and checked first. The database is the last to change, in one step, so
/// after a crash this can be run again.
pub async fn restore(
    source: impl Read + Send + 'static,
    options: Restore,
    database: &DatabaseManager,
    sandbox: &Sandbox,
) -> laravel::Result<Restored> {
    let live = database_file().await?;
    let uploads = uploads_folder()?;
    let key_file = laravel::config().app.storage_path(KEY_FILE);
    let own = Contents::read(&db::default_connection()?).await?;

    if !options.replace && (own.has_users || !files_in(&uploads)?.is_empty()) {
        return Err(taken("This install has data already"));
    }

    let beside = live.parent().unwrap_or(Path::new("."));
    let unfinished = Unfinished::new(beside)?;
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

    let contents = check_database(&open(database, &staged.join(DATABASE))?, &about).await?;
    let new_key = new_key(&fs::read_to_string(staged.join(KEY))?, &key_file)?;

    let packed: BTreeSet<String> = files_in(&staged.join("workspaces"))?
        .iter()
        .filter_map(|path| Some(path.file_name()?.to_str()?.strip_suffix(".tar")?.to_owned()))
        .collect();

    if let Some(stranger) = packed.difference(&contents.sandboxes).next() {
        return Err(Error::msg(format!(
            "This backup has files for {stranger}, but no such nano."
        )));
    }

    let mut warnings = Vec::new();
    let workspaces = if packed.is_empty() && !options.replace {
        None
    } else {
        usable(sandbox, options.without_workspaces || !about.workspaces)?
    };

    if workspaces.is_none() && (!about.workspaces || !packed.is_empty()) {
        warnings.push("The nanos' own files weren't restored.".to_owned());
    }

    let replace = options.replace;

    let (workspaces, warnings) = task::spawn_blocking(move || -> laravel::Result<_> {
        let restored = match workspaces {
            Some(workspaces) => {
                let kept = put_back(
                    &workspaces,
                    &staged,
                    &packed,
                    &contents.sandboxes,
                    &own.sandboxes,
                    replace,
                )?;

                if !kept.is_empty() {
                    warnings.push(format!(
                        "These volumes belong to nanos that aren't in the backup. Delete them with `docker volume \
                         rm` once you're sure: {}",
                        kept.join(" ")
                    ));
                }

                packed.len()
            }
            None => 0,
        };

        Ok((restored, warnings))
    })
    .await??;

    let staged = unfinished.0.join("backup");

    if let Some(key) = new_key {
        let new = unfinished.0.join(KEY);
        io::Write::write_all(&mut archive::create_file(&new)?, key.as_bytes())?;
        fs::rename(new, key_file)?;
    }

    if uploads.exists() {
        fs::rename(&uploads, unfinished.0.join("old-uploads"))?;
    }

    if staged.join(UPLOADS).exists() {
        if let Some(parent) = uploads.parent() {
            archive::create_folder(parent)?;
        }

        fs::rename(staged.join(UPLOADS), &uploads)?;
    }

    swap_database(&live, &staged.join(DATABASE)).await?;

    Ok(Restored {
        version: about.version,
        workspaces,
        warnings,
    })
}

/// What an install's database says it has besides the database.
struct Contents {
    has_users: bool,
    /// The names of the volumes with nanos' files.
    sandboxes: BTreeSet<String>,
    /// The sent files, as paths in a backup.
    uploads: BTreeSet<String>,
    migrations: Vec<String>,
}

impl Contents {
    async fn read(database: &Connection) -> laravel::Result<Self> {
        let tables = names(database, "SELECT name FROM sqlite_master WHERE type = 'table'").await?;
        let has = |table: &str| tables.iter().any(|name| name == table);

        let mut contents = Self {
            has_users: false,
            sandboxes: BTreeSet::new(),
            uploads: BTreeSet::new(),
            migrations: Vec::new(),
        };

        if has("users") {
            contents.has_users = !names(database, "SELECT email FROM users LIMIT 1").await?.is_empty();
        }
        for (table, sql) in [
            ("nanos", "SELECT sandbox FROM nanos"),
            ("leftover_computers", "SELECT sandbox FROM leftover_computers"),
        ] {
            if has(table) {
                contents.sandboxes.extend(names(database, sql).await?);
            }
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
        match contents.sandboxes.iter().find(|name| !is_sandbox(name)) {
            Some(name) => Err(Error::msg(format!(
                "The database has a nano whose computer is called {name:?}. Nanocrew never names one like that."
            ))),
            None => Ok(contents),
        }
    }
}

/// The first column of every row.
async fn names(database: &Connection, sql: &'static str) -> laravel::Result<Vec<String>> {
    let rows = database.query(sql).select().await?;

    rows.iter().map(|row| row.try_get(0)).collect()
}

/// `nanos::hire` names them.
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

/// Fill the nanos' volumes. Returns the ones of nanos the backup doesn't know.
fn put_back(
    workspaces: &Workspaces,
    staged: &Path,
    packed: &BTreeSet<String>,
    nanos: &BTreeSet<String>,
    old_nanos: &BTreeSet<String>,
    replace: bool,
) -> laravel::Result<Vec<String>> {
    if !replace {
        for sandbox in packed {
            if workspaces.exists(sandbox)? {
                return Err(taken(&format!("There's a Docker volume called {sandbox} already")));
            }
        }
    }

    for sandbox in nanos {
        // One without files in the backup had no computer then...
        if replace {
            workspaces.remove(sandbox)?;
        }

        if packed.contains(sandbox) {
            let files = File::open(staged.join(archive::workspace(sandbox)))?;

            if let Err(error) = workspaces.unpack(sandbox, files) {
                // Half of them would look like all of them, and be in the way of another try...
                workspaces.remove(sandbox)?;
                return Err(error);
            }
        }
    }

    let mut kept = Vec::new();

    for sandbox in old_nanos.difference(nanos) {
        if workspaces.exists(sandbox)? {
            kept.push(sandbox.clone());
        }
    }

    Ok(kept)
}

/// Replace the database file in one step.
async fn swap_database(live: &Path, new: &Path) -> laravel::Result<()> {
    // Changes that are still in the log beside it would be mixed into the new database...
    db::query!("PRAGMA wal_checkpoint(TRUNCATE)").statement().await?;

    let log = beside(live, "-wal");

    if fs::metadata(&log).is_ok_and(|log| log.len() > 0) {
        return Err(Error::msg(
            "Something else is using the database. Stop the server, and try again.",
        ));
    }

    remove_if_there(&log)?;
    remove_if_there(&beside(live, "-shm"))?;
    remove_if_there(&beside(live, "-journal"))?;
    fs::rename(new, live)?;

    if let Some(folder) = live.parent() {
        File::open(folder)?.sync_all()?;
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

fn open(database: &DatabaseManager, path: &Path) -> laravel::Result<Connection> {
    // Only options come after a `?`...
    let path = path
        .to_string_lossy()
        .replace('%', "%25")
        .replace('?', "%3f")
        .replace('#', "%23");

    database.connect(ConnectionConfig::new(format!("sqlite://{path}?mode=ro")))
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

fn taken(what: &str) -> Error {
    Error::msg(format!(
        "{what}. Nothing was changed. To delete what's here and put the backup in its place, add --replace."
    ))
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
        if let Err(error) = fs::remove_dir_all(&self.0) {
            tracing::warn!(folder = %self.0.display(), %error, "couldn't clean up after a backup");
        }
    }
}
