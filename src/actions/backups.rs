//! One file with everything an install has: its database, uploads, key and the nanos' own files.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use laravel::config::database::{ConnectionConfig, Database, Source};
use laravel::db::{self, Connection, DatabaseError, DatabaseManager};
use laravel::time::civil::DateTime;
use laravel::time::tz::TimeZone;
use laravel::time::{Dates, Timestamp};
use laravel::{Error, storage, task};

use crate::actions::mail::inbox;
use crate::actions::{nanos, places};
use crate::models::{Computer, NanoFiles, Place};
use crate::services::archive::{self, About, DATABASE, KEY, UPLOADS};
use crate::services::backing_up::{Reporter, Step};
use crate::services::sandbox::{Unavailable, Workspaces};
use crate::services::server_lock::{self, Held};

/// Where `docker/start.sh` keeps the key it made.
const KEY_FILE: &str = "app/app.key";

/// What a backup is called until it's whole, in a folder of its own.
const PART: &str = "backup.tar";

/// Backups and restores are put together in folders that start like this.
const UNFINISHED: &str = ".unfinished-";

/// Where a restore's database and key wait to be moved. `docker/start.sh` knows this name.
const READY: &str = ".restoring";

/// What's left of a restore once its backup is in place, until the computers it replaced are gone.
const REPLACED: &str = ".replaced-";

/// Where a backup is unpacked in such a folder.
const STAGED: &str = "backup";

/// The names of the computers a restore made. They're in the way unless its backup got in place.
const MADE: &str = "volumes";

/// The names of the computers a restore replaces. They're in use until its backup is in place.
const OLD: &str = "replaced";

pub struct Backup {
    pub path: PathBuf,
    pub bytes: u64,
    pub workspaces: usize,
    /// Every backup in the same folder, this one too.
    pub all_bytes: u64,
    /// What the owner should know about what isn't in it.
    pub warnings: Vec<String>,
    /// The nanos whose files are in it.
    pub nanos: BTreeMap<String, NanoFiles>,
    /// Those with a computer here that has no files, each with which computer that is.
    pub missing: BTreeMap<String, String>,
    /// Of the whole file. Only the server takes the time for it.
    pub checksum: Option<String>,
}

/// A backup that's whole, but doesn't have its name yet. Dropping it deletes it.
pub struct Ready {
    unfinished: Unfinished,
    pub backup: Backup,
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

/// One the server makes by itself, or because someone pressed the button. It's read back before it counts.
pub struct FromServer {
    pub automatic: bool,
    /// How big the last one like it was, because nobody knows how much nanos have before it's packed.
    pub likely_bytes: u64,
    pub report: Arc<Reporter>,
}

/// Keeps every other backup of this install away until it's dropped, also one in another process.
#[derive(Debug)]
pub struct Making(#[expect(dead_code, reason = "dropping it lets go of the lock")] Held);

/// Nothing if one is being made already.
pub async fn hold() -> laravel::Result<Option<Making>> {
    let path = beside(&database_file().await?, ".backup-lock");
    let file = File::options().create(true).write(true).truncate(false).open(path)?;

    Ok(Held::at_once(file).map(Making))
}

/// Where backups go, unless the command says otherwise.
pub fn usual_folder() -> PathBuf {
    laravel::config().app.storage_path("backups")
}

/// Save everything to a new file in `folder`. The server can keep running.
pub async fn create(
    folder: Option<PathBuf>,
    without_workspaces: bool,
    database: &DatabaseManager,
) -> laravel::Result<Backup> {
    let making = hold()
        .await?
        .ok_or_else(|| Error::msg("Another backup is being made right now. Try again once it's done."))?;

    make(
        &making,
        folder.unwrap_or_else(usual_folder),
        without_workspaces,
        None,
        database,
    )
    .await?
    .publish()
    .await
}

impl Ready {
    /// Give it its name.
    pub async fn publish(self) -> laravel::Result<Backup> {
        task::spawn_blocking(move || {
            let Self { unfinished, mut backup } = self;
            let folder = backup.path.parent().ok_or_else(|| Error::msg("There's no folder."))?;

            // Unlike a rename, this never takes the place of another backup...
            fs::hard_link(unfinished.0.join(PART), &backup.path).map_err(|error| match error.kind() {
                io::ErrorKind::AlreadyExists => Error::msg("Another backup was made this very second. Try again."),
                _ => error.into(),
            })?;
            File::open(folder)?.sync_all()?;
            backup.all_bytes = size_of_backups(folder)?;

            Ok(backup)
        })
        .await?
    }
}

/// Make one in the server, with nanos' files if those are on this machine.
pub async fn create_in_server(
    making: &Making,
    options: FromServer,
    database: &DatabaseManager,
) -> laravel::Result<Ready> {
    make(making, usual_folder(), false, Some(options), database).await
}

async fn make(
    _making: &Making,
    folder: PathBuf,
    without_workspaces: bool,
    server: Option<FromServer>,
    database: &DatabaseManager,
) -> laravel::Result<Ready> {
    let app = &laravel::config().app;
    let key = app
        .key
        .clone()
        .ok_or_else(|| Error::msg("There's no APP_KEY to back up."))?;
    let mut warnings = Vec::new();

    if !app.previous_keys.is_empty() {
        warnings.push("APP_PREVIOUS_KEYS isn't in the backup. Keep a copy of it yourself.".to_owned());
    }

    archive::create_folder(&folder)?;

    if let Err(error) = sweep(&folder) {
        warnings.push(format!(
            "What an earlier backup left in {} couldn't be deleted: {error}. It starts with {UNFINISHED:?}, and can hold \
             a copy of the database.",
            folder.display()
        ));
    }

    let unfinished = Unfinished::new(&folder)?;

    let uploads = uploads_folder()?;
    let live = database_file().await?;
    let needed = {
        let database = size_of(&live)? + size_of(&beside(&live, "-wal"))?;
        let sent = files_in(&uploads)?
            .iter()
            .try_fold(0, |sum, path| Ok::<_, io::Error>(sum + size_of(path)?))?;

        // The database is copied first, and then goes into the backup too...
        let likely = server.as_ref().map_or(0, |server| server.likely_bytes);
        database + (database + sent).max(likely)
    };
    let spare = match &server {
        Some(_) => spare_for_server(&folder)?,
        None => SPARE,
    };
    make_sure_of_room(&folder, needed, spare)?;

    // Before the files, because a message's files are on disk before its row is saved...
    let copy = unfinished.0.join(DATABASE);
    let target = copy.to_string_lossy().into_owned();
    db::query!("VACUUM INTO {target}").statement().await?;
    leave_out_cards(&open(database, &copy, "rw")?).await?;

    let contents = Contents::read(&open(database, &copy, "ro")?).await?;
    let is_elsewhere = server.is_some() && contents.place() != stored(Place::Local);
    let workspaces = usable(&contents, without_workspaces || is_elsewhere)?;
    let mut about = About::new(workspaces.is_some());
    about.automatic = server.as_ref().is_some_and(|server| server.automatic);

    // The same look a restore takes at it. Nobody may be there to read what this says about it later...
    if server.is_some() {
        check_database(&open(database, &copy, "ro")?, &about).await?;
    }

    let report = server.map(|server| server.report);
    let name = format!(
        "nanocrew-{}-{}.tar",
        about.version,
        laravel::now().format("%Y%m%d-%H%M%S")
    );

    task::spawn_blocking(move || {
        let part = unfinished.0.join(PART);
        let out = Careful {
            file: archive::create_file(&part)?,
            folder: folder.clone(),
            unchecked: 0,
            spare,
            report: report.clone(),
        };
        let at = |step| {
            if let Some(report) = &report {
                report.at(step);
            }
        };
        let mut tar = archive::Writer::new(out, &about)?;

        tar.add(KEY, |out| out.write_all(key.as_bytes()))?;
        tar.add(DATABASE, |out| io::copy(&mut File::open(&copy)?, out))?;

        at(Step::Uploads);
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

        let mut nanos = BTreeMap::new();
        let mut missing = BTreeMap::new();

        if let Some(workspaces) = workspaces {
            for (index, (sandbox, nano)) in contents.nanos.iter().enumerate() {
                at(Step::Nanos {
                    number: index + 1,
                    of: contents.nanos.len(),
                });

                let computer = contents.made_here.get(sandbox).cloned();

                if let Some(made_at) = workspaces.made_at(sandbox)? {
                    tar.add(&archive::workspace(sandbox), |out| workspaces.pack(sandbox, out))?;
                    nanos.insert(nano.clone(), NanoFiles { made_at, computer });
                } else if let Some(computer) = computer {
                    // One that never had a computer here has no files to miss...
                    missing.insert(nano.clone(), computer);

                    if report.is_none() {
                        warnings.push(format!(
                            "{sandbox} had a computer here, but no files of it were found, so none are in this backup."
                        ));
                    }
                }
            }
        } else if report.is_none() {
            // The page says it with every backup...
            warnings.push("The nanos' own files aren't in this backup.".to_owned());
        }

        let file = tar.finish()?.file;
        file.sync_all()?;

        let bytes = file.metadata()?.len();
        let path = folder.join(name);

        // Before it gets its name, so whatever has one is whole...
        let checksum = if report.is_some() {
            at(Step::Checking);
            Some(archive::check(File::open(&part)?)?.1)
        } else {
            None
        };

        Ok(Ready {
            unfinished,
            backup: Backup {
                path,
                bytes,
                all_bytes: 0,
                workspaces: nanos.len(),
                warnings,
                nanos,
                missing,
                checksum,
            },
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
) -> laravel::Result<Restored> {
    // Without opening it. SQLite could change a damaged one while it only looks...
    let live = match configured_file() {
        Some(live) => live,
        None => database_file().await?,
    };
    let _lock = server_lock::hold_for_restore(&live)?;
    let home = live.parent().unwrap_or(Path::new(".")).to_path_buf();
    let uploads = uploads_folder()?;
    let key_file = laravel::config().app.storage_path(KEY_FILE);
    let current_key = finish_key(&home, &key_file)?;

    let (own, is_damaged) = what_is_here(database, &live, options.replace).await?;

    // Files without anyone they belong to are from a restore that was killed. The server deletes those...
    if !options.replace && own.has_users {
        return Err(has_data(&own));
    }

    // Nothing else restores here now, so any that are left were killed. What can't be removed is tried
    // again at the end, and the owner hears of it then...
    if !is_damaged {
        let _ = clear_leftovers(database, &live, Some(Workspaces::here()), &own.sandboxes()).await;
    } else {
        // Some of the volumes they list may be in use, and nothing says which. So those stay...
        clear_leftovers(database, &live, None, &BTreeSet::new()).await?;
    }

    let unfinished = Unfinished::new(&home)?;
    let staged = unfinished.0.join(STAGED);
    let about = unpack(source, &staged, options.max_bytes).await?;
    let new_database = staged.join(DATABASE);
    let contents = check_database(&open(database, &new_database, "rw")?, &about).await?;
    let new_key = new_key(&fs::read_to_string(staged.join(KEY))?, &current_key, &key_file)?;
    let packed = packed_in(&staged, &contents)?;

    let mut warnings = Vec::new();
    let without_workspaces = options.without_workspaces || !about.workspaces;
    // An empty machine without Docker can still take a backup that has nothing for it...
    let workspaces = usable(&contents, without_workspaces || (packed.is_empty() && !options.replace))?;

    if without_workspaces {
        warnings.push("The nanos' own files weren't restored.".to_owned());

        if (!options.replace || is_damaged) && !options.keep_computers {
            warnings.push(
                "The nanos start with empty computers. If the old install is gone and theirs are still there, like in \
                 the same Railway project, restore once more with --replace --keep-computers."
                    .to_owned(),
            );
        }
    }

    let unpacked = if workspaces.is_some() { packed } else { BTreeSet::new() };
    let naming = Naming::of(
        &own,
        &contents,
        &unpacked,
        options.replace && without_workspaces,
        options.keep_computers && without_workspaces,
    );

    adjust(
        &open(database, &new_database, "rw")?,
        &naming.new_names,
        &naming.leftovers,
        &naming.computers,
        &own.own_computers,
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
        let replaced = own.here().into_iter().filter(|name| !strangers.contains(name));
        let made: Vec<String> = naming.new_names.values().cloned().collect();
        fs::write(unfinished.0.join(OLD), replaced.collect::<Vec<_>>().join("\n"))?;
        fs::write(unfinished.0.join(MADE), made.join("\n"))?;
    }

    // Without the files nothing is deleted, also not what the same nanos had here...
    let stays = |name: &String| workspaces.is_none() || strangers.contains(name);
    warnings.extend(forgotten(&own, &naming, stays));

    let aside = is_damaged.then(|| unused(&live, "damaged"));

    let switched = async {
        if let Some(workspaces) = workspaces {
            fill(workspaces, &naming, &unpacked, &staged).await?;
        }

        // Only more files, whose names are never used twice. The server's own sweep removes them if the
        // database never gets here...
        add_files(&staged.join(UPLOADS), &uploads)?;

        if !is_damaged {
            empty_log(&live).await?;
        }

        switch(&live, &unfinished.0, new_key.as_deref(), &key_file, aside.as_deref())
    }
    .await;

    // From here on `clear_leftovers` removes it, because it knows which computers can go...
    unfinished.keep();
    let used = if switched.is_ok() { naming.used } else { own.sandboxes() };
    let mut left = Vec::new();

    match clear_leftovers(database, &live, Some(Workspaces::here()), &used).await {
        Ok(kept) => left.extend(kept),
        Err(error) => left.push(format!("Cleaning up didn't work: {error}")),
    }

    let key_moved = match switched {
        Ok(key_moved) => key_moved,
        Err(error) if left.is_empty() => return Err(error),
        Err(error) => return Err(Error::msg(format!("{error}\n{}", left.join("\n")))),
    };

    // The backup is in place by now, so nothing about the old data is a reason to call it failed...
    if options.replace
        && let Err(error) = remove_old_files(&uploads, &contents)
    {
        left.push(format!(
            "Files sent to the replaced nanos may still be in {}. The server removes them later. {error}",
            uploads.display()
        ));
    }

    if aside.is_some() {
        warnings.push(format!(
            "The database here was damaged, so Nanocrew can't tell which computers its nanos had. Those are still \
             there. `docker volume ls --filter name=nanocrew-` lists every nano's on this machine, with the ones that \
             are in use. If they had any at a provider, look there too. Every damaged database is kept, with private data in it: {}. Once you don't need them, delete \
             them and any file beside them that starts the same.",
            damaged_ones(&live)?.join(" and ")
        ));
    }

    let old_key = match &key_moved {
        Ok(Some(old_key)) => Some(old_key.display().to_string()),
        // It's still the one in place...
        Ok(None) => aside.as_ref().map(|_| key_file.display().to_string()),
        Err(_) => None,
    };

    if options.replace
        && let Some(old_key) = old_key
    {
        warnings.push(format!(
            "The key this install had is in {old_key}. Only that one can read what the old database encrypted."
        ));
    }

    if let Err(error) = key_moved {
        return Err(without_key(&error, &home, &key_file, &[warnings, left].concat()));
    }

    let saved = task::spawn_blocking(saved).await?.unwrap_or_default();

    if saved.iter().any(|saved| saved.automatic) {
        warnings.push(format!(
            "The automatic backups in {} are from before this restore, so they stay there until you delete them.",
            usual_folder().display()
        ));
    }

    if !left.is_empty() {
        warnings.push("The backup is in place, but not everything it replaced is gone.".to_owned());
        warnings.append(&mut left);
    }

    Ok(Restored {
        version: about.version,
        workspaces: unpacked.len(),
        warnings,
    })
}

/// What this install has, and whether its database is damaged. Nobody can say what was in one that is, so it only
/// gets that far when it's to be replaced.
async fn what_is_here(database: &DatabaseManager, live: &Path, replace: bool) -> laravel::Result<(Contents, bool)> {
    match read_own(database, live).await {
        Ok(own) => Ok((own, false)),
        Err(error) if !is_damage(&error) => Err(unreadable(error, live)),
        Err(_) if replace => Ok((Contents::default(), true)),
        Err(error) => Err(Error::msg(format!(
            "The database here is damaged: {error}. Nothing was changed. To put the backup in its place, add \
             --replace. The damaged one is kept beside it, with its key."
        ))),
    }
}

fn has_data(own: &Contents) -> Error {
    let computers = match own.here().len() {
        count if count > 0 => format!(
            " That can also delete the computers its nanos have here ({count}), with their files, unless you add \
             --without-workspaces."
        ),
        _ => String::new(),
    };

    Error::msg(format!(
        "This install has data already. Nothing was changed. To delete what's here and put the backup in its place, \
         add --replace.{computers}"
    ))
}

async fn unpack(source: impl Read + Send + 'static, staged: &Path, max_bytes: u64) -> laravel::Result<About> {
    let to = staged.to_path_buf();
    let about = task::spawn_blocking(move || -> laravel::Result<_> {
        archive::create_folder(&to)?;

        archive::unpack(source, &to, max_bytes)
    })
    .await??;

    for needed in [DATABASE, KEY] {
        if !staged.join(needed).is_file() {
            return Err(Error::msg(format!("This backup has no {needed}.")));
        }
    }

    Ok(about)
}

/// The nanos whose own files are in an unpacked backup.
fn packed_in(staged: &Path, contents: &Contents) -> laravel::Result<BTreeSet<String>> {
    let packed: BTreeSet<String> = files_in(&staged.join("workspaces"))?
        .iter()
        .filter_map(|path| Some(path.file_name()?.to_str()?.strip_suffix(".tar")?.to_owned()))
        .collect();

    match packed.iter().find(|name| !contents.nanos.contains_key(*name)) {
        Some(stranger) => Err(Error::msg(format!(
            "This backup has files for {stranger}, but no such nano."
        ))),
        None => Ok(packed),
    }
}

/// What the computers of restored nanos are called, and where they are.
struct Naming {
    /// By what they're called in the backup.
    new_names: BTreeMap<String, String>,
    /// Those of nanos that are gone, and still have to be deleted.
    leftovers: BTreeSet<String>,
    used: BTreeSet<String>,
    /// With the place of each.
    computers: BTreeSet<(String, String)>,
}

impl Naming {
    /// Every nano gets new names for its files, so it never shares them with whatever the backup was made of, which
    /// may be on this machine too. Only without the files, a nano that's still here keeps them.
    fn of(
        own: &Contents,
        backup: &Contents,
        unpacked: &BTreeSet<String>,
        keeps_files: bool,
        keeps_names: bool,
    ) -> Self {
        let new_names: BTreeMap<String, String> = backup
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
            (true, _) => backup.leftovers(),
            (_, true) => own.leftovers(),
            _ => BTreeSet::new(),
        };
        let used: BTreeSet<String> = new_names.values().chain(&leftovers).cloned().collect();
        let computers = if backup.knows_places {
            let kept = backup.computers.iter().filter(|_| keeps_names);
            let made = new_names
                .iter()
                .filter(|(old, _)| unpacked.contains(*old))
                .map(|(_, new)| (new.clone(), stored(Place::Local)));
            // With another account's key, those of this install would count as gone...
            let still_here = own.computers.iter().filter(|(_, place)| {
                *place == stored(Place::Local) || own.accounts.get(place) == backup.accounts.get(place)
            });

            kept.chain(still_here)
                .cloned()
                .chain(made)
                .filter(|(name, _)| used.contains(name))
                .collect()
        } else {
            // The migration will say so...
            let place = stored(places::server_choice());
            used.iter().map(|name| (name.clone(), place.clone())).collect()
        };

        Self {
            new_names,
            leftovers,
            used,
            computers,
        }
    }
}

/// What to say about computers that stay, though nothing in the restored database names them.
fn forgotten(own: &Contents, naming: &Naming, stays: impl Fn(&String) -> bool) -> Vec<String> {
    let mut staying: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let here = own.here();

    for name in here.iter().filter(|name| !naming.used.contains(*name) && stays(name)) {
        staying.entry(stored(Place::Local)).or_default().insert(name.clone());
    }

    // Whatever else the new database doesn't name would be forgotten, and may cost money...
    for (name, place) in own.computers.difference(&naming.computers) {
        if *place != stored(Place::Local) || !here.contains(name) || stays(name) {
            staying.entry(place.clone()).or_default().insert(name.clone());
        }
    }

    let say = |(place, names): (&String, &BTreeSet<String>)| {
        let names = names.iter().map(String::as_str).collect::<Vec<_>>().join(" ");

        if *place == stored(Place::Local) {
            format!(
                "These computers were in use here, and no nano in the backup has them. Once you're sure, delete them \
                 with `docker volume rm`: {names}. What a nano's browser and tools are signed in to is in other \
                 volumes, with `-profile`, `-browser` or `-home` after the name."
            )
        } else {
            format!(
                "These computers were in use at {}, and Nanocrew forgets them now. You may go on paying for them \
                 until you delete them there: {names}.",
                label(place)
            )
        }
    };

    staying.iter().map(say).collect()
}

/// Put the nanos' own files into their new computers.
async fn fill(
    workspaces: Workspaces,
    naming: &Naming,
    unpacked: &BTreeSet<String>,
    staged: &Path,
) -> laravel::Result<()> {
    let files: Vec<_> = naming
        .new_names
        .iter()
        .filter(|(old, _)| unpacked.contains(*old))
        .map(|(old, new)| (staged.join(archive::workspace(old)), new.clone()))
        .collect();

    task::spawn_blocking(move || {
        for (file, new) in files {
            workspaces.unpack(&new, File::open(file)?)?;
        }

        Ok(())
    })
    .await?
}

fn without_key(error: &io::Error, home: &Path, key_file: &Path, more: &[String]) -> Error {
    Error::msg(format!(
        "The backup is in place, but its key isn't, so saved keys can't be read yet: {error}. Starting Nanocrew's \
         image tries again. To do it yourself, first rename the app.key that's there, if any, and then move {} to {}. \
         Don't delete either, because each may be the only copy.\n{}",
        home.join(READY).join(KEY).display(),
        key_file.display(),
        more.join("\n")
    ))
}

/// What a backup always leaves free. The server is still writing to the same disk.
const SPARE: u64 = 50_000_000;

/// The most a backup leaves free when nobody is there to look at the disk.
const MOST_SPARE: u64 = 2_000_000_000;

/// How much is written between two looks at the free space.
const STRIDE: u64 = 8_000_000;

/// A twentieth of the disk, so that a small one still has room for backups.
fn spare_for_server(folder: &Path) -> io::Result<u64> {
    let disk = rustix::fs::statvfs(folder)?;
    let size = disk.f_blocks.saturating_mul(disk.f_frsize);

    Ok((size / 20).clamp(SPARE, MOST_SPARE))
}

/// There's less room than a backup needs.
#[derive(Debug)]
pub struct NoRoom(String);

impl std::fmt::Display for NoRoom {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for NoRoom {}

fn make_sure_of_room(folder: &Path, needed: u64, spare: u64) -> laravel::Result<()> {
    let free = free_space(folder)?;

    if free >= needed.saturating_add(spare) {
        return Ok(());
    }

    Err(Error::from(NoRoom(format!(
        "There isn't enough room for a backup in {}. It needs at least {} MB, and {} MB are free. The backups already \
         there take up {} MB, so delete the ones you've copied somewhere else.",
        folder.display(),
        megabytes(needed.saturating_add(spare)),
        free / 1_000_000,
        megabytes(size_of_backups(folder)?)
    ))))
}

pub fn free_space(folder: &Path) -> io::Result<u64> {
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

        if is_backup(&name) {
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
    spare: u64,
    /// Only in the server, where others need the disk too.
    report: Option<Arc<Reporter>>,
}

impl Write for Careful {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.unchecked >= STRIDE {
            self.unchecked = 0;
            make_sure_of_room(&self.folder, STRIDE, self.spare).map_err(io::Error::other)?;

            if let Some(report) = &self.report {
                // Or all of it would be written at the end, and every save would wait for that...
                self.file.sync_data()?;
                report.wrote(STRIDE);
            }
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

/// Remove what restores left beside the database, with the computers that nobody uses anymore. Says what
/// has to stay, and why.
///
/// A computer is only deleted when a restore made it and never got in place, or replaced it and did.
/// Those in `used` stay whatever a list says, and so do any that another database there may name.
async fn clear_leftovers(
    database: &DatabaseManager,
    live: &Path,
    workspaces: Option<Workspaces>,
    used: &BTreeSet<String>,
) -> laravel::Result<Vec<String>> {
    let home = live.parent().unwrap_or(Path::new(".")).to_path_buf();
    let ready = home.join(READY);

    if ready.is_dir() && !is_held(&ready) && !has_only_a_key(&ready) {
        retire(&home)?;
    }

    let lists_any = workspaces.is_some() && !lists_in(&home)?.is_empty();
    let others = if lists_any {
        Others::beside(database, live).await?
    } else {
        Others::default()
    };
    let used = used.clone();

    task::spawn_blocking(move || {
        let mut said = Vec::new();
        let mut kept = used.clone();

        for folder in leftovers_in(&home)? {
            let mut removed = || -> laravel::Result<()> {
                if let Some(workspaces) = &workspaces {
                    for volume in volumes_of(&folder, &used)? {
                        if let Some(reason) = others.may_use(&volume) {
                            said.push(format!("{volume} and its files stay, because {reason}."));
                            kept.insert(volume);
                        } else {
                            workspaces.remove(&volume)?;
                        }
                    }

                    if volumes_of(&folder, &used)?.iter().any(|volume| kept.contains(volume)) {
                        return Ok(empty_but_for_list(&folder)?);
                    }
                }

                Ok(fs::remove_dir_all(&folder)?)
            };

            // Its list is needed to try again, but not the copy of the backup...
            if let Err(error) = removed() {
                empty_but_for_list(&folder)?;
                said.push(format!("Cleaning up didn't work: {error}"));
            }
        }

        said.extend(left_behind(&home, &kept));

        Ok(said)
    })
    .await?
}

/// Other databases in the same folder, whose nanos may use what a list says can go.
#[derive(Default)]
struct Others {
    named: BTreeMap<String, PathBuf>,
    unreadable: Vec<PathBuf>,
}

impl Others {
    async fn beside(database: &DatabaseManager, live: &Path) -> laravel::Result<Self> {
        let mut others = Self::default();

        for path in databases_beside(live)? {
            let found = if is_kept_damaged(&path) || !path.exists() {
                None
            } else {
                read_own(database, &path).await.ok()
            };

            match found {
                Some(contents) => {
                    others
                        .named
                        .extend(contents.sandboxes().into_iter().map(|name| (name, path.clone())));
                }
                None => others.unreadable.push(path),
            }
        }

        Ok(others)
    }

    fn may_use(&self, volume: &str) -> Option<String> {
        if let Some(path) = self.named.get(volume) {
            return Some(format!("{} names it", path.display()));
        }

        let path = self.unreadable.first()?;

        Some(format!("{} may name it, and can't be read", path.display()))
    }
}

/// Every other database in the folder of this one, also damaged ones, and links to one.
fn databases_beside(live: &Path) -> io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();

    for entry in fs::read_dir(live.parent().unwrap_or(Path::new(".")))? {
        let path = entry?.path();

        if path == live {
            continue;
        }

        match fs::metadata(&path) {
            Ok(file) if file.is_file() => {}
            Ok(_) => continue,
            // Nothing says what a broken link led to...
            Err(_) => {
                found.push(path);
                continue;
            }
        }

        let mut start = Vec::new();
        File::open(&path)?.take(16).read_to_end(&mut start)?;

        if start == b"SQLite format 3\0" || is_kept_damaged(&path) || beside(&path, ".server-lock").exists() {
            found.push(path);
        }
    }

    found.sort();

    Ok(found)
}

/// Whether a restore moved this damaged database aside. Its logs don't count.
fn is_kept_damaged(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();

    name.contains(".damaged-") && !name.ends_with("-wal") && !name.ends_with("-journal") && !name.ends_with("-shm")
}

fn damaged_ones(live: &Path) -> io::Result<Vec<String>> {
    let found = databases_beside(live)?;

    Ok(found
        .iter()
        .filter(|path| is_kept_damaged(path))
        .map(|path| path.display().to_string())
        .collect())
}

/// Take `READY` away in one step, before anything in it is deleted. If it were killed in between, a key
/// without its database would say that the backup is in place. The new name keeps what is known now:
/// whether it is.
fn retire(home: &Path) -> io::Result<()> {
    let ready = home.join(READY);
    let kind = if ready.join(DATABASE).exists() {
        UNFINISHED
    } else {
        REPLACED
    };

    fs::rename(&ready, home.join(format!("{kind}{}", laravel::str::uuid7())))?;
    File::open(home)?.sync_all()
}

/// The file in a folder that lists the computers to delete with it.
fn list_in(folder: &Path) -> &'static str {
    let name = folder.file_name().unwrap_or_default().to_string_lossy();

    if name.starts_with(REPLACED) { OLD } else { MADE }
}

fn lists_in(home: &Path) -> io::Result<Vec<PathBuf>> {
    let folders = leftovers_in(home)?.into_iter();

    Ok(folders
        .map(|folder| folder.join(list_in(&folder)))
        .filter(|list| size_of(list).is_ok_and(|bytes| bytes > 0))
        .collect())
}

/// A backup in the folder, as it says itself.
pub struct Saved {
    pub name: String,
    pub bytes: u64,
    pub made_at: Timestamp,
    /// Whether a schedule made it. That can also have been another install's.
    pub automatic: bool,
    pub workspaces: bool,
}

/// Every backup in the usual folder, the newest first. Other files there are left out.
pub fn saved() -> io::Result<Vec<Saved>> {
    let folder = usual_folder();
    let mut found = Vec::new();
    let entries = match fs::read_dir(&folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(found),
        entries => entries?,
    };

    for entry in entries {
        let entry = entry?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };

        if !is_backup(&name) || !entry.file_type()?.is_file() {
            continue;
        }

        // One that can't be read isn't ours, or isn't one...
        let Ok(about) = File::open(entry.path()).map_err(Error::from).and_then(About::of) else {
            continue;
        };
        let file = entry.metadata()?;
        let changed = file.modified().ok().and_then(|at| Timestamp::try_from(at).ok());

        found.push(Saved {
            bytes: file.len(),
            // A copy has a new date, but not a new name...
            made_at: made_at(&name).or(changed).unwrap_or(Timestamp::UNIX_EPOCH),
            automatic: about.automatic,
            workspaces: about.workspaces,
            name,
        });
    }

    found.sort_by(|one, other| (other.made_at, &other.name).cmp(&(one.made_at, &one.name)));

    Ok(found)
}

fn is_backup(name: &str) -> bool {
    name.starts_with("nanocrew-") && name.ends_with(".tar")
}

/// The moment in a backup's name.
fn made_at(name: &str) -> Option<Timestamp> {
    let (rest, time) = name.strip_suffix(".tar")?.rsplit_once('-')?;
    let (_, day) = rest.rsplit_once('-')?;
    let shown = DateTime::strptime("%Y%m%d-%H%M%S", format!("{day}-{time}")).ok()?;

    TimeZone::UTC.to_timestamp(shown).ok()
}

/// Where a backup in the usual folder is. Nothing for any other name.
pub fn find(name: &str) -> io::Result<Option<PathBuf>> {
    let is_there = saved()?.iter().any(|saved| saved.name == name);

    Ok(is_there.then(|| usual_folder().join(name)))
}

/// Whether a backup in the usual folder is there, and still what it was.
pub fn is_unchanged(name: &str, checksum: &str) -> io::Result<bool> {
    match find(name)? {
        Some(path) => Ok(archive::checksum(File::open(path)?)? == checksum),
        None => Ok(false),
    }
}

/// Delete one of the backups in the usual folder, and nothing else.
pub fn remove(name: &str) -> io::Result<()> {
    match find(name)? {
        Some(path) => remove_if_there(&path),
        None => Ok(()),
    }
}

/// Remove what a backup in the usual folder left when the server was killed.
pub async fn sweep_after_backups() -> laravel::Result<()> {
    task::spawn_blocking(|| {
        let folder = usual_folder();

        if folder.is_dir() { Ok(sweep(&folder)?) } else { Ok(()) }
    })
    .await?
}

/// What went wrong with a backup in the server, for whoever runs the install.
pub fn explain(error: &Error) -> String {
    let folder = usual_folder();
    let folder = folder.display();
    let full =
        || format!("The disk with {folder} is full. Free some space, or delete backups you’ve copied elsewhere.");
    let denied = || {
        format!(
            "Nanocrew may not read or write everything it has to in {folder} or its data. Check who owns those files."
        )
    };

    for cause in error.chain() {
        if let Some(unavailable) = cause.downcast_ref::<Unavailable>() {
            return unavailable.reason();
        }

        match cause.downcast_ref::<io::Error>().map(io::Error::kind) {
            Some(io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded) => return full(),
            Some(io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem) => return denied(),
            _ => {}
        }
    }

    match code_of(error).map(|code| code & 0xff) {
        Some(FULL) => full(),
        Some(READONLY | CANTOPEN) => denied(),
        Some(CORRUPT | NOTADB) => {
            "The database is damaged, so it can’t be backed up. Restore the last backup that worked.".to_owned()
        }
        _ => error.to_string(),
    }
}

/// Delete copies of the database that a killed restore left beside it. The list of its volumes
/// stays for the next restore, which can tell which of them are still in use.
pub async fn sweep_after_restores() -> laravel::Result<()> {
    let live = database_file().await?;

    task::spawn_blocking(move || Ok(sweep(live.parent().unwrap_or(Path::new(".")))?)).await?
}

/// Remove what backups and restores left in a folder when they were killed.
fn sweep(folder: &Path) -> io::Result<()> {
    let left = folders_in(folder, UNFINISHED)?;

    if left.is_empty() {
        return Ok(());
    }

    // `Unfinished::new` holds this until its folder is locked too...
    let _turn = Held::lock(File::open(folder)?)?;

    for path in left {
        if !is_held(&path) {
            empty_but_for_list(&path)?;
        }
    }

    Ok(())
}

fn folders_in(folder: &Path, start: &str) -> io::Result<Vec<PathBuf>> {
    let mut found = Vec::new();

    for entry in fs::read_dir(folder)? {
        let entry = entry?;

        if entry.file_type()?.is_dir() && entry.file_name().to_string_lossy().starts_with(start) {
            found.push(entry.path());
        }
    }

    Ok(found)
}

/// Whether a backup or restore is working in it. Also when nobody can tell.
fn is_held(folder: &Path) -> bool {
    match File::open(folder) {
        Err(error) => error.kind() != io::ErrorKind::NotFound,
        Ok(folder) => Held::at_once(folder).is_none(),
    }
}

/// Delete everything in a folder except its list of computers, and the folder too if it lists none.
fn empty_but_for_list(folder: &Path) -> io::Result<()> {
    let list = list_in(folder);
    let lists_some = match fs::read(folder.join(list)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(_) => true,
        Ok(list) => !list.trim_ascii().is_empty(),
    };

    if !lists_some {
        return match fs::remove_dir_all(folder) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    }

    for entry in fs::read_dir(folder)? {
        let entry = entry?;

        if entry.file_name() == list {
            continue;
        }

        if entry.file_type()?.is_dir() {
            fs::remove_dir_all(entry.path())?;
        } else {
            fs::remove_file(entry.path())?;
        }
    }

    Ok(())
}

/// The folders restores left beside the database, without `READY`, which may hold a key that isn't in
/// place yet.
fn leftovers_in(home: &Path) -> io::Result<Vec<PathBuf>> {
    let mut folders = folders_in(home, UNFINISHED)?;
    folders.extend(folders_in(home, REPLACED)?);
    folders.retain(|folder| !is_held(folder));

    Ok(folders)
}

/// Whether the database that goes with this key is in place, and only the key isn't. `READY` comes and
/// goes with both of them in one step, so only moving that database leaves the key alone there.
fn has_only_a_key(ready: &Path) -> bool {
    ready.join(KEY).exists() && !ready.join(DATABASE).exists()
}

/// The computers to delete with a folder, without those in `used`.
fn volumes_of(folder: &Path, used: &BTreeSet<String>) -> io::Result<Vec<String>> {
    let list = match fs::read_to_string(folder.join(list_in(folder))) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        list => list?,
    };

    Ok(list
        .lines()
        .filter(|name| is_sandbox(name) && !used.contains(*name))
        .map(str::to_owned)
        .collect())
}

/// What to tell the owner when those couldn't all be removed. Those in `used` are to stay.
fn left_behind(home: &Path, used: &BTreeSet<String>) -> Option<String> {
    let mut folders = leftovers_in(home).ok()?;
    let nobody = BTreeSet::new();
    // One that only lists computers which stay is no problem...
    folders.retain(|folder| {
        let (all, unused) = (volumes_of(folder, &nobody), volumes_of(folder, used));
        !matches!((all, unused), (Ok(all), Ok(unused)) if !all.is_empty() && unused.is_empty())
    });

    if folders.is_empty() {
        return None;
    }

    let volumes: Vec<String> = folders
        .iter()
        .flat_map(|folder| volumes_of(folder, used).unwrap_or_default())
        .collect();
    let containers = volumes.join(" ");
    let volumes: Vec<String> = volumes.iter().flat_map(|name| Workspaces::volumes(name)).collect();
    let folders: Vec<String> = folders.iter().map(|folder| folder.display().to_string()).collect();
    let mut said = "The next restore removes what's left. To do it yourself:".to_owned();

    if !volumes.is_empty() {
        let names = volumes.join(" ");
        said.push_str(&format!(
            " nanos' files nobody uses are in Docker volumes, so run `docker rm --force {containers}` and `docker volume \
             rm --force {names}`. Then"
        ));
    }

    said.push_str(&format!(
        " delete {}, which can hold a copy of your data.",
        folders.join(" and ")
    ));

    Some(said)
}

fn remove_old_files(uploads: &Path, new: &Contents) -> io::Result<()> {
    for path in files_in(uploads)? {
        if !new.uploads.contains(&inside(uploads, &path)) {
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
    computers: &BTreeSet<(String, String)>,
    own_computers: &BTreeSet<String>,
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

    // These have no files in a backup. So one is only kept if this install has it still, and never when the name
    // could be another install's...
    if has_table(database, "coding_computers").await? {
        for sandbox in names(database, "SELECT sandbox FROM coding_computers").await? {
            if !leftovers.contains(&sandbox) {
                db::query!(database, "DELETE FROM coding_computers WHERE sandbox = {sandbox}")
                    .delete()
                    .await?;
            }
        }
    }

    // Someone may have disconnected one since, and a copy of this install must never get into it...
    if has_table(database, "own_computers").await? {
        for key in names(database, OWN_COMPUTERS).await? {
            if !own_computers.contains(&key) {
                db::query!(
                    database,
                    "DELETE FROM own_computers WHERE public_key || ' ' || (SELECT public_key FROM own_computer_keys LIMIT 1) = {key}"
                )
                .delete()
                .await?;
            }
        }

        for left in [
            "DELETE FROM own_computer_codes",
            "DELETE FROM own_commands WHERE own_computer_id NOT IN (SELECT id FROM own_computers)",
            "DELETE FROM nano_own_computer WHERE own_computer_id NOT IN (SELECT id FROM own_computers)",
            "DELETE FROM own_computer_keys WHERE NOT EXISTS (SELECT 1 FROM own_computers)",
        ] {
            database.query(left).delete().await?;
        }
    }

    if has_table(database, "computers").await? {
        let now = laravel::now();

        for (sandbox, place) in computers_in(database).await?.difference(computers) {
            db::query!(
                database,
                "DELETE FROM computers WHERE sandbox = {sandbox} AND place = {place}"
            )
            .delete()
            .await?;
        }

        // The rows that stay know more than these...
        for (sandbox, place) in computers {
            db::query!(
                database,
                "INSERT OR IGNORE INTO computers (sandbox, place, created_at, updated_at) VALUES ({sandbox}, {place}, {now}, {now})"
            )
            .statement()
            .await?;
        }
    }

    // Whoever restores may still need any backup that's there, so none is known and deleted by itself any more. And
    // what the old install missed is no reason to hurry...
    if has_table(database, "backup_runs").await? {
        database.query("DELETE FROM backup_runs").delete().await?;
        database
            .query("UPDATE backup_schedules SET next_run_at = NULL, told = 0")
            .update()
            .await?;
    }

    // Mails that came since the backup were read already, and its numbers may belong to others by now. So
    // reading starts again with what comes next, and nothing goes out a second time...
    if has_table(database, "mailboxes").await? {
        database
            .query("UPDATE mailboxes SET numbering = NULL, read_up_to = NULL")
            .update()
            .await?;
        database.query("DELETE FROM mails WHERE NOT handled").delete().await?;
        database.query("DELETE FROM mail_outgoing").delete().await?;
        database.query("DELETE FROM mail_codes").delete().await?;

        if has_table(database, "mails_sent").await? {
            let unknown = "It may have been sent, or not, because a backup was restored since.";
            db::query!(
                database,
                "UPDATE mails_kept SET answer_problem = {unknown} WHERE id IN \
                 (SELECT kept_mail_id FROM mails_sent WHERE sent_at IS NULL AND problem IS NULL)"
            )
            .update()
            .await?;
            db::query!(
                database,
                "UPDATE mails_sent SET problem = {unknown} WHERE sent_at IS NULL AND problem IS NULL"
            )
            .update()
            .await?;
        }

        // And someone who has one of those could send it again...
        let (mark, expires_at) = (inbox::RESTORED, laravel::now().timestamp() + inbox::MAX_AGE);
        db::query!(
            database,
            "INSERT OR REPLACE INTO mail_fingerprints (fingerprint, expires_at) VALUES ({mark}, {expires_at})"
        )
        .statement()
        .await?;
    }

    // A yes to a mail or a call that nobody had used yet may have been used since. So its card comes back, which
    // `runs::recover` does for one that's running without an answer...
    if has_column(database, "runs", "waits_in").await? {
        database
            .query(
                "UPDATE runs SET status = 'running', approved = NULL \
                 WHERE status IN ('queued', 'running') AND waits_in IS NOT NULL AND approved = 1 AND EXISTS \
                 (SELECT 1 FROM json_each(review) AS item \
                  WHERE json_extract(item.value, '$.tool') IN ('write_mail', 'answer_mail', 'place_call'))",
            )
            .update()
            .await?;
    }

    // The old install may have sent these since...
    if has_table(database, "queued_messages").await? {
        database
            .query("UPDATE queued_messages SET paused = 'stopped' WHERE paused IS NULL")
            .update()
            .await?;
    }

    // Nor send a coding agent off again for what it may have done since...
    if has_column(database, "coding_sessions", "waiting").await? {
        let now = laravel::now();
        db::query!(
            database,
            "UPDATE coding_sessions SET command = NULL, ended = 'stopped', ended_at = {now}, quiet = 1, \
             pull_request_id = NULL WHERE command IS NOT NULL AND waiting IS NOT NULL"
        )
        .update()
        .await?;
    }

    if pause_routines {
        database
            .query("UPDATE routines SET active = 0, next_run_at = NULL")
            .update()
            .await?;
    }

    Ok(())
}

/// People's own computers, each by its key and by the one this install proves itself to it with.
const OWN_COMPUTERS: &str =
    "SELECT own_computers.public_key || ' ' || own_computer_keys.public_key FROM own_computers, own_computer_keys";

/// What an install's database says it has besides the database.
#[derive(Default)]
struct Contents {
    has_users: bool,
    /// Where each nano's files are, and which nano it is, however often a restore renamed those.
    nanos: BTreeMap<String, String>,
    /// The computers that were made and not removed, each with its place. Trials are among them.
    computers: BTreeSet<(String, String)>,
    /// Those on this machine, each with which one it is. After a reset it's another one.
    made_here: BTreeMap<String, String>,
    /// See `OWN_COMPUTERS`.
    own_computers: BTreeSet<String>,
    /// Whether the database says where they are. Before it did, the server's configuration decided.
    knows_places: bool,
    /// The place the owner chose.
    chosen: Option<String>,
    /// Whose key opens a place.
    accounts: BTreeMap<String, String>,
    /// The sent files, as paths in a backup.
    uploads: BTreeSet<String>,
    migrations: Vec<String>,
}

impl Contents {
    fn sandboxes(&self) -> BTreeSet<String> {
        let made = self.computers.iter().map(|(name, _)| name);

        self.nanos
            .keys()
            .chain(made.filter(|name| !is_trial(name)))
            .cloned()
            .collect()
    }

    /// Computers without a nano: those of coding agents, and of deleted nanos that are still to be removed.
    fn leftovers(&self) -> BTreeSet<String> {
        let mut names = self.sandboxes();
        names.retain(|name| !self.nanos.contains_key(name));

        names
    }

    /// Those that may have files on this machine.
    fn here(&self) -> BTreeSet<String> {
        let mut names = self.sandboxes();
        names.retain(|name| {
            let mut places = self.computers.iter().filter(|(made, _)| made == name).peekable();

            if places.peek().is_none() {
                self.place() == stored(Place::Local)
            } else {
                places.any(|(_, place)| *place == stored(Place::Local))
            }
        });

        names
    }

    /// Where nanos have their computers.
    fn place(&self) -> String {
        self.chosen.clone().unwrap_or_else(|| stored(places::server_choice()))
    }

    async fn read(database: &Connection) -> laravel::Result<Self> {
        let tables = names(database, "SELECT name FROM sqlite_master WHERE type = 'table'").await?;
        let has = |table: &str| tables.iter().any(|name| name == table);

        let mut contents = Self::default();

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
        if has("computers") {
            contents.knows_places = true;
            contents.computers = computers_in(database).await?;
            let here = stored(Place::Local);
            let rows = db::query!(
                database,
                "SELECT sandbox, id || ' ' || COALESCE(created_at, '') FROM computers WHERE place = {here}"
            )
            .select()
            .await?;

            for row in rows {
                contents.made_here.insert(row.try_get(0)?, row.try_get(1)?);
            }
        } else {
            let mut made: Vec<String> = contents.nanos.keys().cloned().collect();

            if has("leftover_computers") {
                made.extend(names(database, "SELECT sandbox FROM leftover_computers").await?);
            }

            let place = stored(places::server_choice());
            contents
                .computers
                .extend(made.into_iter().map(|name| (name, place.clone())));
        }
        if has("computer_places") {
            let rows = database
                .query("SELECT place, chosen, account FROM computer_places")
                .select()
                .await?;

            for row in rows {
                let place: String = row.try_get(0)?;

                if row.try_get(1)? {
                    contents.chosen = Some(place.clone());
                }
                if let Some(account) = row.try_get(2)? {
                    contents.accounts.insert(place, account);
                }
            }
        }
        if has("own_computers") {
            contents.own_computers.extend(names(database, OWN_COMPUTERS).await?);
        }
        if has("uploads") {
            contents
                .uploads
                .extend(names(database, "SELECT path FROM uploads WHERE path <> ''").await?);
        }
        if has("shared_files") {
            contents
                .uploads
                .extend(names(database, "SELECT path FROM shared_files WHERE path <> ''").await?);
        }
        if has("recordings") {
            contents
                .uploads
                .extend(names(database, "SELECT path FROM recordings").await?);
        }
        if has("queued_messages") {
            let paths = "SELECT json_extract(file.value, '$.path') FROM queued_messages, json_each(files) AS file";
            contents.uploads.extend(names(database, paths).await?);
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

/// The live database has a page that can't be read.
#[derive(Debug)]
struct Damaged(String);

impl std::fmt::Display for Damaged {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Damaged {}

/// What a database here holds, once it's known to be whole. Read-only, because closing any other
/// connection can write the log into a damaged file.
async fn read_own(database: &DatabaseManager, live: &Path) -> laravel::Result<Contents> {
    if !live.exists() {
        return Ok(Contents::default());
    }

    let own = read_only(database, live)?;
    let health = db::query!(own, "PRAGMA quick_check(1)").scalar::<String>().await;
    let health = health.map_err(|error| match code_of(&error) {
        // Only a connection that writes can undo what's half done...
        Some(READONLY_ROLLBACK) => Error::msg(
            "The database here was cut off in the middle of a change. Nothing was changed. Start Nanocrew once, so \
             it can clean that up, stop it, and try again.",
        ),
        _ => error,
    })?;

    match health.as_deref() {
        Some("ok") => Contents::read(&own).await,
        problem => Err(Damaged(problem.unwrap_or("it can't be checked").to_owned()).into()),
    }
}

/// Say what to do when SQLite's own words are all there is.
fn unreadable(error: Error, live: &Path) -> Error {
    // Someone is using it, and has to stop...
    if error.downcast_ref::<DatabaseError>().is_none() || code_of(&error).is_some_and(|code| code & 0xff == BUSY) {
        return error;
    }

    let name = live.file_name().unwrap_or_default().to_string_lossy();

    Error::msg(format!(
        "The database here can't be read: {error}. Nothing was changed. If it stays that way, rename {}, and in the \
         same way {name}-wal, {name}-shm and {name}-journal if they're there. Then restore again. The computers its \
         nanos had stay.",
        live.display()
    ))
}

fn read_only(database: &DatabaseManager, path: &Path) -> laravel::Result<Connection> {
    database.connect(ConnectionConfig::new(format!(
        "{}?mode=ro&busy_timeout=5000",
        url(path)
    )))
}

/// SQLite's codes, with their details in the higher bits.
const BUSY: u32 = 5;
const READONLY: u32 = 8;
const FULL: u32 = 13;
const CANTOPEN: u32 = 14;
const READONLY_ROLLBACK: u32 = 8 | 3 << 8;
const IOERR_READ: u32 = 10 | 1 << 8;
const IOERR_SHORT_READ: u32 = 10 | 2 << 8;
const IOERR_DATA: u32 = 10 | 32 << 8;
const IOERR_CORRUPTFS: u32 = 10 | 33 << 8;
const CORRUPT: u32 = 11;
const NOTADB: u32 = 26;

/// Whether the database file itself is the problem, and not someone who's using it.
fn is_damage(error: &Error) -> bool {
    if error.downcast_ref::<Damaged>().is_some() {
        return true;
    }

    if let Some(DatabaseError::ColumnDecode { .. }) = error.downcast_ref() {
        return true;
    }

    code_of(error).is_some_and(means_damage)
}

/// A disk that's full or a file that can't be locked says nothing about the database.
fn means_damage(code: u32) -> bool {
    matches!(code, IOERR_READ | IOERR_SHORT_READ | IOERR_DATA | IOERR_CORRUPTFS)
        || matches!(code & 0xff, CORRUPT | NOTADB)
}

fn code_of(error: &Error) -> Option<u32> {
    match error.downcast_ref()? {
        DatabaseError::Database(error) => error.code.as_deref()?.parse().ok(),
        _ => None,
    }
}

async fn has_table(database: &Connection, table: &str) -> laravel::Result<bool> {
    let tables = names(database, "SELECT name FROM sqlite_master WHERE type = 'table'").await?;

    Ok(tables.iter().any(|name| name == table))
}

/// None of them is there if the table isn't.
async fn has_column(database: &Connection, table: &str, column: &str) -> laravel::Result<bool> {
    let found = db::query!(
        database,
        "SELECT name FROM pragma_table_info({table}) WHERE name = {column}"
    )
    .select()
    .await?;

    Ok(!found.is_empty())
}

async fn computers_in(database: &Connection) -> laravel::Result<BTreeSet<(String, String)>> {
    let rows = database.query("SELECT sandbox, place FROM computers").select().await?;

    rows.iter().map(|row| Ok((row.try_get(0)?, row.try_get(1)?))).collect()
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

/// Whether it's from "Test connection", which removes its computer again.
fn is_trial(name: &str) -> bool {
    name.strip_prefix(Computer::TRIAL)
        .is_some_and(|id| is_sandbox(&format!("nanocrew-{id}")))
}

/// A place as the database has it. One from a newer version may be there too, so it's not read as a `Place`.
fn stored(place: Place) -> String {
    serde_json::to_value(place)
        .ok()
        .and_then(|name| Some(name.as_str()?.to_owned()))
        .unwrap_or_default()
}

fn label(stored: &str) -> &str {
    match serde_json::from_value::<Place>(serde_json::json!(stored)) {
        Ok(place) => place.label(),
        Err(_) => stored,
    }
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

/// Put a key in place that the last restore couldn't, and say which one this install uses.
fn finish_key(home: &Path, key_file: &Path) -> laravel::Result<String> {
    let current = laravel::config().app.key.clone().unwrap_or_default();
    let ready = home.join(READY);

    if !has_only_a_key(&ready) {
        return Ok(current);
    }

    let waiting = ready.join(KEY);
    let is_from_file = fs::read_to_string(key_file).is_ok_and(|saved| saved.trim() == current.trim());
    let key = fs::read_to_string(&waiting)?;

    place_key(&waiting, key_file).map_err(|error| {
        Error::msg(format!(
            "The key of the last restore isn't in place yet. First rename the app.key that's there, if any, and then \
             move {} to {}. Nothing was changed: {error}",
            waiting.display(),
            key_file.display()
        ))
    })?;

    Ok(if is_from_file { key } else { current })
}

/// Move a key into place. The one that was there may be the only copy, so it's kept, and this says where.
fn place_key(waiting: &Path, key_file: &Path) -> io::Result<Option<PathBuf>> {
    let current = match fs::read(key_file) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
        current => current?,
    };
    let is_needed = !current.trim_ascii().is_empty() && current.trim_ascii() != fs::read(waiting)?.trim_ascii();
    let kept = is_needed.then(|| unused(key_file, "old"));

    if let Some(kept) = &kept {
        fs::hard_link(key_file, kept)?;
    }

    if let Err(error) = fs::rename(waiting, key_file) {
        if let Some(kept) = &kept {
            let _ = fs::remove_file(kept);
        }

        return Err(error);
    }

    Ok(kept)
}

/// A name beside a file that nothing has yet, also not with one of SQLite's endings.
fn unused(file: &Path, what: &str) -> PathBuf {
    let name = beside(file, &format!(".{what}-{}", laravel::now().format("%Y%m%d-%H%M%S")));
    let is_free = |path: &PathBuf| {
        ["", "-wal", "-journal"]
            .iter()
            .all(|ending| !beside(path, ending).exists())
    };
    let mut free = name.clone();
    let mut number = 2;

    while !is_free(&free) {
        free = beside(&name, &format!(".{number}"));
        number += 1;
    }

    free
}

/// The key to save, if this install doesn't use the backup's yet.
fn new_key(backup: &str, current: &str, key_file: &Path) -> laravel::Result<Option<String>> {
    let backup = backup.trim();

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

/// Changes that are still in the log beside the database would be mixed into a new one.
async fn empty_log(live: &Path) -> laravel::Result<()> {
    db::query!("PRAGMA wal_checkpoint(TRUNCATE)").statement().await?;

    if fs::metadata(beside(live, "-wal")).is_ok_and(|log| log.len() > 0) {
        return Err(Error::msg(
            "Something else is using the database. Stop it, and try again. Nothing was changed.",
        ));
    }

    Ok(())
}

/// Replace the database with the one staged in `work`, in one step, and the key right after. `docker/start.sh` puts the key in place
/// if this is killed in between.
///
/// An error means the old database is still there. If only the key didn't get where it belongs, that's
/// the inner one, which otherwise says where the old key is. With `aside`, the old database is kept there.
fn switch(
    live: &Path,
    work: &Path,
    key: Option<&str>,
    key_file: &Path,
    aside: Option<&Path>,
) -> laravel::Result<io::Result<Option<PathBuf>>> {
    let home = live.parent().unwrap_or(Path::new("."));
    let ready = home.join(READY);
    fs::rename(work.join(STAGED).join(DATABASE), work.join(DATABASE))?;
    // The rest is where it belongs by now. Nothing else would delete it if this were killed later...
    fs::remove_dir_all(work.join(STAGED))?;

    if let Some(key) = key {
        let mut file = archive::create_file(&work.join(KEY))?;
        file.write_all(key.as_bytes())?;
        file.sync_all()?;
    }

    File::open(work)?.sync_all()?;
    // Never with only one of the two...
    fs::rename(work, &ready)?;
    File::open(home)?.sync_all()?;

    if let Some(aside) = aside {
        // With its logs, which may help someone who tries to repair it...
        for ending in ["", "-wal", "-journal"] {
            match fs::hard_link(beside(live, ending), beside(aside, ending)) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                linked => linked?,
            }
        }
    }

    for ending in ["-wal", "-shm", "-journal"] {
        remove_if_there(&beside(live, ending))?;
    }

    fs::rename(ready.join(DATABASE), live)?;

    if let Err(error) = File::open(home).and_then(|home| home.sync_all()) {
        tracing::warn!(%error, "couldn't make sure that the restored database is on disk");
    }

    Ok(match key {
        Some(_) => place_key(&ready.join(KEY), key_file),
        None => Ok(None),
    })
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
    let found = db::query!("SELECT file FROM pragma_database_list WHERE name = 'main'")
        .scalar::<String>()
        .await;

    match found {
        // SQLite doesn't even say where a damaged one is...
        Err(error) if is_damage(&error) => configured_file().ok_or(error),
        found => found?
            .filter(|file| !file.is_empty())
            .map(PathBuf::from)
            .ok_or_else(|| Error::msg("The database isn't in a file, so there's nowhere to restore one to.")),
    }
}

/// Where the settings say the database is, or will be.
fn configured_file() -> Option<PathBuf> {
    let config = laravel::config();
    let databases = config.section::<Database>();

    let Source::Url(url) = &databases.connections.get(&databases.default)?.source else {
        return None;
    };
    let path = url.strip_prefix("sqlite:")?.split('?').next()?;
    let path = path.strip_prefix("//").unwrap_or(path);

    if path.is_empty() || path == ":memory:" || path.contains('%') || url.contains("mode=memory") {
        return None;
    }

    // The same path as SQLite's, because the lock is beside it...
    let path = config.app.base_path.join(path);

    match fs::canonicalize(&path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            Some(fs::canonicalize(path.parent()?).ok()?.join(path.file_name()?))
        }
        found => found.ok(),
    }
}

/// A backup holds the key too, so whoever got one could read every number in it. So people enter their cards
/// again after a restore, and nothing of them stays in a page that's free now either.
async fn leave_out_cards(copy: &Connection) -> laravel::Result<()> {
    if !has_table(copy, "payment_cards").await? {
        return Ok(());
    }

    copy.query("PRAGMA secure_delete = ON").statement().await?;
    copy.query("UPDATE payments SET payment_card_id = NULL")
        .update()
        .await?;
    copy.query("DELETE FROM nano_payment_card").delete().await?;
    copy.query("DELETE FROM payment_cards").delete().await?;
    copy.query("VACUUM").statement().await?;

    Ok(())
}

fn open(database: &DatabaseManager, path: &Path, mode: &str) -> laravel::Result<Connection> {
    // Without a log beside it, everything is in the one file, which is all that's ever moved...
    database.connect(ConnectionConfig::new(format!(
        "{}?mode={mode}&journal_mode=delete",
        url(path)
    )))
}

/// A database's address, to which options can be added.
fn url(path: &Path) -> String {
    let path = path
        .to_string_lossy()
        .replace('%', "%25")
        .replace('?', "%3f")
        .replace('#', "%23");

    format!("sqlite://{path}")
}

fn uploads_folder() -> laravel::Result<PathBuf> {
    storage::disk("local")?
        .path(UPLOADS)?
        .ok_or_else(|| Error::msg("Uploads aren't on this machine, so back them up where they are."))
}

fn usable(contents: &Contents, without_workspaces: bool) -> laravel::Result<Option<Workspaces>> {
    let place = contents.place();

    if without_workspaces {
        Ok(None)
    } else if place == stored(Place::Local) {
        Ok(Some(Workspaces::here()))
    } else {
        Err(Error::msg(format!(
            "At {} every nano's files are on a machine of its own, which this can't reach. To go on without their \
             files, add --without-workspaces.",
            label(&place)
        )))
    }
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

/// A private folder to work in, which goes away with everything in it. It's locked, so `sweep` can tell
/// it from one that was left behind.
struct Unfinished(
    PathBuf,
    #[expect(dead_code, reason = "dropping it lets go of the lock")] Option<Held>,
);

impl Unfinished {
    /// Leave the folder to `clear_leftovers`, which also looks at what's in it.
    fn keep(mut self) {
        self.0 = PathBuf::new();
    }

    fn new(folder: &Path) -> io::Result<Self> {
        // A disk that can't lock can't sweep either, so the folder is safe there too...
        let _turn = Held::lock(File::open(folder)?);

        let path = folder.join(format!("{UNFINISHED}{}", laravel::str::uuid7()));
        archive::create_folder(&path)?;
        let held = File::open(&path).ok().and_then(Held::at_once);

        Ok(Self(path, held))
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
    use crate::services::server_lock::while_programs_start;

    #[test]
    fn what_is_left_behind_is_named() {
        let home = std::env::temp_dir().join(format!("nanocrew-left-{}", std::process::id()));
        let folder = home.join(format!("{UNFINISHED}one"));
        let gone = "nanocrew-01a2a084-0378-7392-bbb9-8b0d3b36f29a";
        let used = "nanocrew-01a2a084-0b40-72da-b88b-79935ac48928";
        fs::create_dir_all(&folder).expect("a folder to try it in");
        fs::write(folder.join(MADE), format!("{gone}\n{used}\nsomeone-elses\n")).expect("a folder to try it in");

        let said = left_behind(&home, &BTreeSet::from([used.to_owned()])).expect("a folder is left");

        assert!(
            said.contains(&format!(
                "docker volume rm --force {gone} {gone}-browser {gone}-profile {gone}-home {gone}-tailscale`"
            )),
            "{said}"
        );
        assert!(said.contains(&folder.display().to_string()), "{said}");
        assert!(!said.contains(used) && !said.contains("someone-elses"), "{said}");

        fs::remove_dir_all(&folder).expect("a folder to try it in");
        assert!(left_behind(&home, &BTreeSet::new()).is_none());
        fs::remove_dir(&home).expect("a folder to try it in");
    }

    /// A folder to work in, which is gone afterwards.
    struct Folder(PathBuf);

    impl Folder {
        fn new() -> io::Result<Self> {
            let path = std::env::temp_dir().join(format!("nanocrew-{}", laravel::str::uuid7()));
            fs::create_dir(&path)?;

            Ok(Self(path))
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_new_database_never_meets_the_old_ones_logs() -> laravel::Result<()> {
        let home = Folder::new()?;
        let live = home.0.join("database.sqlite");
        let work = home.0.join("work");
        fs::write(&live, "old")?;
        fs::create_dir_all(work.join(STAGED))?;
        fs::write(work.join(STAGED).join(DATABASE), "new")?;
        for ending in ["-wal", "-shm", "-journal"] {
            fs::write(beside(&live, ending), "old")?;
        }

        switch(&live, &work, None, &home.0.join("app.key"), None)??;

        assert_eq!(fs::read(&live)?, b"new");
        for ending in ["-wal", "-shm", "-journal"] {
            assert!(!beside(&live, ending).exists(), "{ending}");
        }

        Ok(())
    }

    #[test]
    fn a_key_that_cannot_be_put_in_place_is_kept() -> laravel::Result<()> {
        let home = Folder::new()?;
        let live = home.0.join("database.sqlite");
        let work = home.0.join("work");
        let key_file = home.0.join("app.key");
        fs::write(&live, "old")?;
        fs::create_dir_all(work.join(STAGED))?;
        fs::write(work.join(STAGED).join(DATABASE), "new")?;
        // No file can take the place of a folder...
        fs::create_dir(&key_file)?;

        assert!(switch(&live, &work, Some("key"), &key_file, None)?.is_err());
        fs::remove_dir(&key_file)?;
        fs::write(home.0.join(READY).join(OLD), "")?;

        assert_eq!(fs::read(&live)?, b"new");
        assert!(leftovers_in(&home.0)?.is_empty());
        assert_eq!(fs::read(home.0.join(READY).join(KEY))?, b"key");

        Ok(())
    }

    #[test]
    fn a_folder_nobody_works_in_is_never_held() -> laravel::Result<()> {
        let home = Folder::new()?;

        // For a moment, a program that starts has a copy of every open file...
        while_programs_start(|| {
            for _ in 0..3_000 {
                let unfinished = Unfinished::new(&home.0)?;
                let path = unfinished.0.clone();
                assert!(is_held(&path));

                unfinished.keep();
                // The second look comes right after the first let go...
                assert!(!is_held(&path) && !is_held(&path));
                fs::remove_dir(&path)?;
            }

            Ok(())
        })
    }

    #[test]
    fn only_a_bad_file_counts_as_damaged() {
        // SQLITE_CORRUPT, one with details, SQLITE_NOTADB, and reads that failed or came up short...
        for code in [11, 779, 26, 266, 522] {
            assert!(means_damage(code), "{code}");
        }

        // Busy, full, read-only, can't open, and no room or lock for the shared memory beside it...
        for code in [5, 13, 8, 776, 14, 10, 778, 3850, 4618, 4874, 5130, 5386] {
            assert!(!means_damage(code), "{code}");
        }
    }

    #[tokio::test]
    async fn a_key_never_takes_the_only_copy_of_another() -> laravel::Result<()> {
        let home = Folder::new()?;
        let (waiting, key_file) = (home.0.join("waiting"), home.0.join("app.key"));
        fs::write(&waiting, "first")?;
        assert_eq!(place_key(&waiting, &key_file)?, None);

        let mut kept = Vec::new();
        let app = crate::configure().for_testing(&home.0).create();
        for key in ["second", "third"] {
            fs::write(&waiting, key)?;
            // Also twice in the same second...
            let old = app.scope(async || place_key(&waiting, &key_file)).await?;
            kept.push(old.expect("the old key"));
        }

        assert_eq!(fs::read(&key_file)?, b"third");
        assert_eq!(fs::read(&kept[0])?, b"first");
        assert_eq!(fs::read(&kept[1])?, b"second");

        // The same one again needs no copy...
        fs::write(&waiting, "third\n")?;
        assert_eq!(place_key(&waiting, &key_file)?, None);

        Ok(())
    }

    #[test]
    fn the_room_left_is_checked_while_a_backup_is_written() -> io::Result<()> {
        let folder = Folder::new()?;
        let mut out = Careful {
            file: File::create(folder.0.join("backup.tar"))?,
            // Nobody can say how much room there is here...
            folder: folder.0.join("nowhere"),
            unchecked: 0,
            spare: SPARE,
            report: None,
        };

        out.write_all(&vec![0; usize::try_from(STRIDE).expect("a size")])?;
        assert!(out.write_all(b"more").is_err());

        Ok(())
    }
}
