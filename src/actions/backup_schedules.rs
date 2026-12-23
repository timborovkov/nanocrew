//! Backups the server makes, by a schedule or when whoever runs the install asks.
//!
//! `backups` makes the file. This decides when, writes down how it went, deletes old ones and says when they
//! stop working.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use laravel::db::{self, DatabaseManager, Json};
use laravel::model::{create, update};
use laravel::task;
use laravel::time::tz::TimeZone;
use laravel::time::{Timestamp, ToSpan};
use serde::Serialize;

use super::backups::{self, Backup, FromServer, Making, Saved};
use super::{notices, places, spaces};
use crate::models::{BackupRun, BackupSchedule, BackupStatus, BadSchedule, Nano, NanoFiles, Place, User};
use crate::services::backing_up::{BackingUp, Progress, Turn};
use crate::services::feed::Feed;
use crate::services::sandbox::{NotPacked, Unread};

/// The page about them.
pub const PAGE: &str = "/settings/backups";

/// How long to remember a backup whose file is gone.
const REMEMBER_DAYS: i64 = 365;

const EVERY_DAY: [i8; 7] = [1, 2, 3, 4, 5, 6, 7];
const USUAL_TIME: &str = "03:00";
const USUAL_KEEP: u32 = 7;

const CUT_OFF: &str = "Nanocrew was stopped while it made this backup.";

/// How often one backup may begin, when the server is stopped in the middle of it.
const MAX_ATTEMPTS: u32 = 2;

/// Everything the page shows.
#[derive(Serialize)]
pub struct BackupsCard {
    schedule: ScheduleCard,
    last: Option<LastCard>,
    /// How far the one is that's being made.
    making: Option<Progress>,
    /// The newest first.
    saved: Vec<SavedCard>,
    /// How much room there's left. Empty before the first one, and if nobody can tell.
    free_bytes: Option<u64>,
    /// Why the backups can't be listed.
    problem: Option<String>,
    /// The place nanos' files are in, if backups can't reach it.
    files_at: Option<&'static str>,
}

#[derive(Serialize)]
struct ScheduleCard {
    enabled: bool,
    days: Vec<i8>,
    time: String,
    keep: u32,
    next_run_at: Option<Timestamp>,
}

/// How the last attempt went.
#[derive(Serialize)]
struct LastCard {
    automatic: bool,
    worked: bool,
    problem: Option<String>,
    notes: Vec<String>,
    at: Timestamp,
}

#[derive(Serialize)]
struct SavedCard {
    name: String,
    bytes: u64,
    made_at: Timestamp,
    automatic: bool,
    /// Whether it makes room for newer ones by itself.
    expires: bool,
    /// Why it doesn't, though it's old enough.
    kept: Option<String>,
    workspaces: bool,
}

pub async fn card() -> laravel::Result<BackupsCard> {
    let schedule = BackupSchedule::query().first().await?;
    let last = BackupRun::query()
        .filter(BackupRun::status.ne(BackupStatus::Running))
        .order_by(BackupRun::id.desc())
        .first()
        .await?;
    let place = places::current().await?;
    let (saved, free_bytes) =
        task::spawn_blocking(|| (backups::saved(), backups::free_space(&backups::usual_folder()).ok())).await?;
    let (saved, problem) = match saved {
        Ok(saved) => (saved, None),
        Err(error) => (Vec::new(), Some(backups::explain(&error.into()))),
    };
    let keep = schedule.as_ref().map_or(USUAL_KEEP, |schedule| schedule.keep);
    let reader = User::installer().await?;
    let mut reasons = BTreeMap::new();

    for (run, fate) in fates(&saved, keep).await? {
        let reason = match fate {
            Fate::Kept(nanos) => Some(format!(
                "Kept, because newer automatic ones don’t have these files of {}.",
                named(&nanos, reader.as_ref()).await?
            )),
            Fate::Stays | Fate::Goes => None,
        };
        reasons.insert(run.file.unwrap_or_default(), reason);
    }

    Ok(BackupsCard {
        schedule: ScheduleCard {
            enabled: schedule.as_ref().is_some_and(|schedule| schedule.enabled),
            days: schedule
                .as_ref()
                .map_or(EVERY_DAY.to_vec(), |schedule| schedule.days.0.clone()),
            time: schedule
                .as_ref()
                .map_or(USUAL_TIME.to_owned(), |schedule| schedule.time.clone()),
            keep,
            next_run_at: schedule.and_then(|schedule| schedule.next_run_at),
        },
        last: last.map(|last| LastCard {
            automatic: last.automatic,
            worked: last.status == BackupStatus::Done,
            problem: last.problem,
            notes: last.notes.0,
            at: last.updated_at,
        }),
        making: laravel::resolve::<BackingUp>().await?.progress(),
        saved: saved
            .into_iter()
            .map(|saved| SavedCard {
                expires: matches!(reasons.get(&saved.name), Some(None)),
                kept: reasons.remove(&saved.name).flatten(),
                name: saved.name,
                bytes: saved.bytes,
                made_at: saved.made_at,
                automatic: saved.automatic,
                workspaces: saved.workspaces,
            })
            .collect(),
        free_bytes,
        problem,
        files_at: (place != Place::Local).then(|| place.label()),
    })
}

/// What someone chose on the page.
pub struct Choice {
    pub enabled: bool,
    pub days: Vec<i8>,
    pub time: String,
    pub keep: u32,
}

pub async fn save(user: &User, mut choice: Choice) -> laravel::Result<Result<(), BadSchedule>> {
    choice.days.sort_unstable();
    choice.days.dedup();

    let now = laravel::now().timestamp();
    let next = match BackupSchedule::next(&choice.days, &choice.time, &user.zone(), now) {
        Ok(Some(next)) => choice.enabled.then_some(next),
        Ok(None) => {
            return Ok(Err(BadSchedule {
                field: "days",
                message: "Choose at least one day.",
            }));
        }
        Err(bad) => return Ok(Err(bad)),
    };

    db::transaction(async |_tx| match BackupSchedule::query().first().await? {
        Some(mut schedule) => {
            // Whoever turns it on again wants to know if it still fails...
            let told = schedule.told && schedule.enabled;
            // One that's due is made, whatever is chosen for those after it...
            let due = schedule.next_run_at.filter(|due| schedule.enabled && *due <= now);
            update!(schedule {
                told: told,
                enabled: choice.enabled,
                days: Json(choice.days.clone()),
                time: choice.time.trim().to_owned(),
                keep: choice.keep,
                next_run_at: next.map(|next| due.unwrap_or(next)),
            })
            .await
        }
        None => create!(BackupSchedule {
            enabled: choice.enabled,
            days: Json(choice.days.clone()),
            time: choice.time.trim(),
            keep: choice.keep,
            next_run_at: next,
        })
        .await
        .map(drop),
    })
    .await?;

    announce().await?;

    Ok(Ok(()))
}

/// Go by someone's new timezone instead of the one `before`, if it's theirs that counts.
pub async fn follow(user: &User, before: &TimeZone) -> laravel::Result<()> {
    if !User::runs_install(user.id).await? {
        return Ok(());
    }

    let now = laravel::now().timestamp();
    let schedule = BackupSchedule::query()
        .filter(BackupSchedule::enabled.eq(true))
        .first()
        .await?;

    // If that time of the day is over in the new one, it would be left out, and be a week later. So the old one
    // stays, also when it's due already...
    let is_over = |next: Timestamp| {
        let shown = before.to_datetime(next);
        user.zone().to_timestamp(shown).is_ok_and(|there| there <= now)
    };

    if let Some(mut schedule) = schedule
        && !schedule.next_run_at.is_some_and(|next| next <= now || is_over(next))
    {
        let next = schedule.next_after(&user.zone(), now);
        update!(schedule { next_run_at: next }).await?;
    }

    Ok(())
}

/// Start one now. Says why not if another is being made.
pub async fn start_by_hand() -> laravel::Result<Result<(), String>> {
    let Some(turn) = laravel::resolve::<BackingUp>().await?.begin() else {
        return Ok(Err("A backup is being made already.".to_owned()));
    };
    let making = match backups::hold().await {
        Ok(Some(making)) => making,
        Ok(None) => {
            return Ok(Err(
                "Someone is making a backup with the command right now. Try again once it’s done.".to_owned(),
            ));
        }
        Err(error) => return Ok(Err(backups::explain(&error))),
    };

    // What was cut off is dealt with first, so there's only ever one that runs...
    settle_cut_off(false).await?;
    let run = begin(false).await?;
    go(run, making, turn).await?;

    Ok(Ok(()))
}

/// Start the automatic backup that's due, or was cut off. However many were missed, it's one.
pub async fn start_due() -> laravel::Result<()> {
    // While this is held, nothing here makes one. So whatever the database says is running was cut off...
    let Some(turn) = laravel::resolve::<BackingUp>().await?.begin() else {
        return Ok(());
    };
    let schedule = BackupSchedule::query()
        .filter(BackupSchedule::enabled.eq(true))
        .first()
        .await?;
    let zone = User::installer().await?.map_or(TimeZone::UTC, |user| user.zone());
    let now = laravel::now().timestamp();

    // None is planned after a restore. One that's too far away was, by a clock that was ahead...
    if let Some(mut schedule) = schedule.clone() {
        let next = schedule.next_after(&zone, now);

        if schedule.next_run_at.is_none() || schedule.next_run_at > next {
            update!(schedule { next_run_at: next }).await?;
        }
    }

    let again = settle_cut_off(schedule.is_some()).await?;
    let due = schedule.filter(|schedule| schedule.next_run_at.is_some_and(|next| next <= now));

    if again.is_none() && due.is_none() {
        return Ok(());
    }

    // The command is making one, so the next tick looks again...
    let making = match backups::hold().await {
        Ok(Some(making)) => Ok(making),
        Ok(None) => return Ok(()),
        Err(error) => Err(error),
    };

    let run = db::transaction(async |_tx| {
        if let Some(mut schedule) = due.clone() {
            let next = schedule.next_after(&zone, now);
            update!(schedule { next_run_at: next }).await?;
        }

        match again.clone() {
            Some(mut run) => {
                update!(run {
                    attempts: run.attempts + 1
                })
                .await?;

                Ok(run)
            }
            None => begin(true).await,
        }
    })
    .await?;

    match making {
        Ok(making) => go(run, making, turn).await,
        Err(error) => finish(run, Err(error)).await,
    }
}

/// Write down that one begins. What failed before says nothing any more.
async fn begin(automatic: bool) -> laravel::Result<BackupRun> {
    BackupRun::query()
        .filter(BackupRun::status.eq(BackupStatus::Failed))
        .delete()
        .await?;

    create!(BackupRun {
        automatic: automatic,
        status: BackupStatus::Running,
        attempts: 1_u32,
        notes: Json(Vec::new()),
    })
    .await
}

/// Clear up after one that ended with the server. Returns it if it should be made after all. Call it only
/// while nothing else can be making one.
async fn settle_cut_off(retry: bool) -> laravel::Result<Option<BackupRun>> {
    let left = BackupRun::query()
        .filter(BackupRun::status.eq(BackupStatus::Running))
        .order_by(BackupRun::id.asc())
        .get()
        .await?;

    if left.is_empty() {
        return Ok(None);
    }

    // It can hold a copy of the whole database, so it doesn't wait for the next backup...
    if let Err(error) = backups::sweep_after_backups().await {
        tracing::warn!(%error, "couldn't delete what a backup left behind");
    }

    let mut again = None;

    for run in left {
        // It got its name, and only that wasn't written down any more...
        if let (Some(file), Some(checksum)) = (run.file.clone(), run.checksum.clone())
            && task::spawn_blocking(move || backups::is_unchanged(&file, &checksum))
                .await?
                .unwrap_or(false)
        {
            finish(run, Ok(())).await?;
            continue;
        }

        if retry && run.automatic && run.attempts < MAX_ATTEMPTS && again.is_none() {
            again = Some(run);
        } else {
            finish(run, Err(laravel::Error::msg(CUT_OFF))).await?;
        }
    }

    Ok(again)
}

/// Make it in the background. A server that stops doesn't wait for it, because that could take hours.
async fn go(mut run: BackupRun, making: Making, turn: Turn) -> laravel::Result<()> {
    announce().await?;

    let feed = laravel::resolve::<Feed>().await?;
    let user = User::installer().await?;
    let reporter = turn.reporter(move || {
        if let Some(user) = &user {
            feed.person_changed(user);
        }
    });

    task::spawn(async move {
        let options = FromServer {
            automatic: run.automatic,
            likely_bytes: likely_bytes().await,
            report: Arc::new(reporter),
        };
        let made = async {
            let database = laravel::resolve::<DatabaseManager>().await?;
            let ready = backups::create_in_server(&making, options, &database).await?;

            // Before it gets its name, or nobody would know it after a crash...
            write_down(&mut run, &ready.backup).await?;
            ready.publish().await.map(drop)
        }
        .await;

        if let Err(error) = finish(run, made).await {
            tracing::error!(%error, "couldn't save how a backup went");
        }

        // Only now may the next one begin...
        drop((making, turn));

        if let Err(error) = announce().await {
            tracing::warn!(%error, "couldn't tell pages that a backup is done");
        }
    });

    Ok(())
}

/// How big the last one was, if it's still there.
async fn likely_bytes() -> u64 {
    let saved = task::spawn_blocking(backups::saved).await;

    match saved {
        Ok(Ok(saved)) => saved.first().map_or(0, |last| last.bytes),
        _ => 0,
    }
}

async fn write_down(run: &mut BackupRun, made: &Backup) -> laravel::Result<()> {
    let known = known(run).await?;
    // Someone may have deleted a nano or reset its computer since the backup began...
    let computers = computers_here().await?;
    let has_that = |nano: &String, computer: &String| computers.get(nano) == Some(computer);
    let mut lost = BTreeMap::new();

    for (nano, computer) in &made.missing {
        if has_that(nano, computer) && loss_since(&known, nano, computer, None).is_some() {
            lost.insert(nano.clone(), computer.clone());
        }
    }

    for (nano, NanoFiles { made_at, computer }) in &made.nanos {
        if let Some(computer) = computer
            && has_that(nano, computer)
            && loss_since(&known, nano, computer, Some(made_at)) == Some(false)
        {
            lost.insert(nano.clone(), computer.clone());
        }
    }

    let mut notes = missed(&lost, &made.nanos).await?;
    notes.extend(made.warnings.iter().cloned());

    update!(run {
        file: made.path.file_name().map(|name| name.to_string_lossy().into_owned()),
        bytes: Some(made.bytes),
        checksum: made.checksum.clone(),
        nanos: Json(made.nanos.clone()),
        lost: Json(lost),
        notes: Json(notes),
    })
    .await
}

/// The backups the server knew before this one, the newest first.
async fn known(run: &BackupRun) -> laravel::Result<Vec<BackupRun>> {
    BackupRun::query()
        .filter(BackupRun::status.eq(BackupStatus::Done))
        .filter(BackupRun::id.lt(run.id))
        .order_by(BackupRun::id.desc())
        .get()
        .await
}

/// Which computer each nano has on this machine, both like in `BackupRun::lost`.
async fn computers_here() -> laravel::Result<BTreeMap<String, String>> {
    let here = Place::Local;
    let rows = db::query!(
        "SELECT nanos.id || ' ' || nanos.created_at, computers.id || ' ' || COALESCE(computers.created_at, '') FROM nanos \
         JOIN computers ON computers.sandbox = nanos.sandbox AND computers.place = {here}"
    )
    .select()
    .await?;

    rows.iter().map(|row| Ok((row.try_get(0)?, row.try_get(1)?))).collect()
}

/// Look in these backups, the newest first, for files that were on a nano's computer and aren't any more.
/// `made_at` is for those that are there now, if any. Returns whether the owner heard of the loss with an
/// automatic backup since, or nothing if there was none.
fn loss_since(known: &[BackupRun], nano: &str, computer: &str, made_at: Option<&str>) -> Option<bool> {
    let mut is_told = false;

    for run in known {
        let files = run.nanos.0.get(nano).filter(|files| files.is_on(computer));

        if files.is_some_and(|files| Some(files.made_at.as_str()) != made_at) {
            return Some(is_told);
        }

        is_told |= run.automatic && (files.is_some() || run.lost.0.contains_key(nano));
    }

    None
}

/// What to say about files that were lost. A nano that's in the backup already has new ones.
async fn missed(lost: &BTreeMap<String, String>, nanos: &BTreeMap<String, NanoFiles>) -> laravel::Result<Vec<String>> {
    let reader = User::installer().await?;
    let (renewed, missing): (Vec<_>, Vec<_>) = lost.keys().cloned().partition(|nano| nanos.contains_key(nano));
    let mut said = Vec::new();

    if !missing.is_empty() {
        said.push(format!(
            "It doesn’t have the files of {}, because they’re gone from this machine. Older backups may still have \
             them.",
            named(&missing, reader.as_ref()).await?
        ));
    }

    if !renewed.is_empty() {
        said.push(format!(
            "It has new files of {}, because the old ones are gone from this machine. Older backups may still have \
             those.",
            named(&renewed, reader.as_ref()).await?
        ));
    }

    Ok(said)
}

async fn finish(mut run: BackupRun, made: laravel::Result<()>) -> laravel::Result<()> {
    if let Err(error) = made {
        return failed(run, &error).await;
    }

    let known = known(&run).await?;
    let is_news = run.automatic
        && run.lost.0.iter().any(|(nano, computer)| {
            let made_at = run.nanos.0.get(nano).map(|files| files.made_at.as_str());

            loss_since(&known, nano, computer, made_at) == Some(false)
        });

    db::transaction(async |_tx| {
        update!(run {
            status: BackupStatus::Done
        })
        .await?;

        if is_news && let Some(user) = User::installer().await? {
            let missed = missed(&run.lost.0, &run.nanos.0).await?.join(" ");
            notices::backup_misses_files(&user, &missed).await?;
        }

        if let Some(mut schedule) = BackupSchedule::query().first().await?
            && schedule.told
        {
            update!(schedule { told: false }).await?;
        }

        Ok(())
    })
    .await?;

    if !run.automatic {
        return Ok(());
    }

    // The backup itself worked, whatever comes of this...
    if let Err(error) = delete_old().await {
        tracing::warn!(%error, "couldn't delete old backups");
        let mut notes = run.notes.0.clone();
        notes.push(format!("Old backups couldn’t be deleted. {}", backups::explain(&error)));
        update!(run { notes: Json(notes) }).await?;
    }

    Ok(())
}

async fn failed(mut run: BackupRun, error: &laravel::Error) -> laravel::Result<()> {
    tracing::warn!(%error, automatic = run.automatic, "a backup failed");

    let installer = User::installer().await?;
    let unread = error.chain().find_map(|cause| cause.downcast_ref::<NotPacked>());
    let problem = match unread {
        Some(unread) => not_packed(unread, installer.as_ref()).await?,
        None => backups::explain(error),
    };

    db::transaction(async |_tx| {
        update!(run {
            status: BackupStatus::Failed,
            problem: Some(problem.clone()),
        })
        .await?;

        if !run.automatic {
            return Ok(());
        }

        // Once, until one works again...
        if let Some(mut schedule) = BackupSchedule::query().first().await?
            && !schedule.told
            && let Some(user) = &installer
        {
            update!(schedule { told: true }).await?;
            notices::backup_failed(user, &problem).await?;
        }

        Ok(())
    })
    .await
}

/// Why a nano's files couldn't be read.
async fn not_packed(NotPacked { name, why }: &NotPacked, reader: Option<&User>) -> laravel::Result<String> {
    let nanos = db::query!("SELECT id || ' ' || created_at FROM nanos WHERE sandbox = {name}")
        .scalar::<String>()
        .await?;
    let who = named(nanos.as_slice(), reader).await?;

    Ok(match why {
        Unread::Failed(_) => {
            format!("The files of {who} couldn’t be read from its computer. Check that Docker works and has room.")
        }
        Unread::Silent(_) => format!(
            "The files of {who} couldn’t be read, because nothing came from Docker for minutes. Check that it works."
        ),
    })
}

/// These nanos by name, as `BackupRun::nanos` has them. Those in spaces the reader isn't in stay unnamed.
async fn named(nanos: &[String], reader: Option<&User>) -> laravel::Result<String> {
    let mut names = Vec::new();
    let mut others = 0;

    for (key, nano) in living().await? {
        if !nanos.contains(&key) {
            continue;
        }

        match reader {
            Some(reader) if spaces::role(reader, nano.space_id).await?.is_some() => names.push(nano.name),
            _ => others += 1,
        }
    }

    match others {
        0 => {}
        1 => names.push("a nano in another space".to_owned()),
        others => names.push(format!("{others} nanos in other spaces")),
    }

    Ok(match names.split_last() {
        None => "a deleted nano".to_owned(),
        Some((last, [])) => last.clone(),
        Some((last, before)) => format!("{} and {last}", before.join(", ")),
    })
}

/// Every nano there is, by its number and when it was hired, like in `BackupRun::nanos`.
async fn living() -> laravel::Result<BTreeMap<String, Nano>> {
    let rows = db::query!("SELECT id, id || ' ' || created_at FROM nanos")
        .select()
        .await?;
    let mut keys = BTreeMap::new();

    for row in rows {
        keys.insert(row.try_get::<u64>(0)?, row.try_get::<String>(1)?);
    }

    let nanos = Nano::query().get().await?;

    Ok(nanos
        .into_iter()
        .filter_map(|nano| Some((keys.remove(&nano.id)?, nano)))
        .collect())
}

/// The automatic backups this install made and still knows, the newest first.
async fn ours() -> laravel::Result<Vec<BackupRun>> {
    BackupRun::query()
        .filter(BackupRun::automatic.eq(true))
        .filter(BackupRun::status.eq(BackupStatus::Done))
        .order_by(BackupRun::id.desc())
        .get()
        .await
}

/// Whether this file looks like what came of that run. Only its checksum says so for sure, and that takes
/// reading all of it.
fn is_of(run: &BackupRun, saved: &Saved) -> bool {
    saved.automatic && run.file.as_deref() == Some(&saved.name) && run.bytes == Some(saved.bytes)
}

/// What becomes of an automatic backup.
#[derive(Debug, PartialEq, Eq)]
enum Fate {
    /// It's one of the newest.
    Stays,
    /// It isn't, but these nanos may need it.
    Kept(Vec<String>),
    Goes,
}

/// Decide about these backups, the newest first, by the nanos whose files each has. `nanos` are those there are
/// now, each with the computer it has here, if any.
///
/// For each nano three stay, however old: the newest with its files, the newest from before the latest loss, and
/// the newest from before the first loss on the computer it has now. It lost its files between two backups if
/// both have files from that computer, but not the same.
fn sort_out(
    backups: &[&BTreeMap<String, NanoFiles>],
    keep: usize,
    nanos: &BTreeMap<String, Option<String>>,
) -> Vec<Fate> {
    let mut needed = vec![Vec::new(); backups.len()];

    for (nano, computer) in nanos {
        let newest = backups.iter().position(|files| files.contains_key(nano));
        let on_it: Vec<(usize, &str)> = backups
            .iter()
            .enumerate()
            .filter_map(|(index, files)| {
                let files = files.get(nano)?;

                files
                    .is_on(computer.as_deref()?)
                    .then_some((index, files.made_at.as_str()))
            })
            .collect();
        let mut before_losses = on_it
            .windows(2)
            .filter(|pair| pair[0].1 != pair[1].1)
            .map(|pair| pair[1].0);
        let latest = before_losses.next();
        let first = before_losses.next_back();

        for index in BTreeSet::from([newest, latest, first]).into_iter().flatten() {
            needed[index].push(nano.clone());
        }
    }

    needed
        .into_iter()
        .enumerate()
        .map(|(index, nanos)| {
            if index < keep {
                Fate::Stays
            } else if nanos.is_empty() {
                Fate::Goes
            } else {
                Fate::Kept(nanos)
            }
        })
        .collect()
}

/// The automatic backups that are still there, the newest first, with what becomes of each.
async fn fates(saved: &[Saved], keep: u32) -> laravel::Result<Vec<(BackupRun, Fate)>> {
    let mut runs = ours().await?;
    runs.retain(|run| saved.iter().any(|saved| is_of(run, saved)));

    let mut computers = computers_here().await?;
    let nanos = living()
        .await?
        .into_keys()
        .map(|nano| {
            let computer = computers.remove(&nano);

            (nano, computer)
        })
        .collect();
    let backups: Vec<_> = runs.iter().map(|run| &run.nanos.0).collect();
    let fates = sort_out(&backups, usize::try_from(keep)?.max(1), &nanos);

    Ok(runs.into_iter().zip(fates).collect())
}

/// Make room, right after an automatic backup worked. Whatever the schedule here didn't make stays: those by
/// hand, copies from elsewhere, and those from after the backup this install was restored from.
async fn delete_old() -> laravel::Result<()> {
    let Some(schedule) = BackupSchedule::query().first().await? else {
        return Ok(());
    };
    let saved = task::spawn_blocking(backups::saved).await??;

    // Those someone deleted...
    BackupRun::query()
        .filter(BackupRun::status.eq(BackupStatus::Done))
        .filter(BackupRun::file.is_null())
        .delete()
        .await?;

    let long_ago = Timestamp::from(laravel::now() - REMEMBER_DAYS.days());

    let old = BackupRun::query()
        .filter(BackupRun::created_at.lt(long_ago))
        .get()
        .await?;
    let (there, gone): (Vec<_>, Vec<_>) = old
        .into_iter()
        .partition(|run| saved.iter().any(|saved| run.file.as_deref() == Some(&saved.name)));

    // Without any that are as old, they may all be on a disk that comes back...
    if !there.is_empty() {
        for run in gone {
            run.delete().await?;
        }
    }

    for (run, fate) in fates(&saved, schedule.keep).await? {
        if fate != Fate::Goes {
            continue;
        }

        if let (Some(file), Some(checksum)) = (run.file.clone(), run.checksum.clone()) {
            task::spawn_blocking(move || {
                // Another one can have the same name and size, and that isn't ours to delete...
                if backups::is_unchanged(&file, &checksum)? {
                    backups::remove(&file)
                } else {
                    Ok(())
                }
            })
            .await??;
        }

        run.delete().await?;
    }

    Ok(())
}

/// Delete one that someone picked.
pub async fn remove(name: &str) -> laravel::Result<Result<(), String>> {
    let file = name.to_owned();

    if let Err(error) = task::spawn_blocking(move || backups::remove(&file)).await? {
        return Ok(Err(backups::explain(&error.into())));
    }

    // The page still shows how the last one went, and when, so this goes once there's a newer one...
    db::query!("UPDATE backup_runs SET file = NULL, checksum = NULL, nanos = '{{}}' WHERE file = {name}")
        .update()
        .await?;

    announce().await?;

    Ok(Ok(()))
}

async fn announce() -> laravel::Result<()> {
    if let Some(user) = User::installer().await? {
        laravel::resolve::<Feed>().await?.person_changed(&user);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Say what becomes of these backups of nanos `a` and `b`, which are on computer 2 now. `a13` is a backup
    /// with files of `a` from computer 1, of which these are the third.
    fn fates(keep: usize, backups: &[&str]) -> String {
        let backups: Vec<BTreeMap<String, NanoFiles>> = backups
            .iter()
            .map(|nanos| {
                nanos
                    .split_whitespace()
                    .map(|nano| (nano[..1].to_owned(), files(&nano[1..2], &nano[2..])))
                    .collect()
            })
            .collect();
        let nanos = ["a", "b"].map(|nano| (nano.to_owned(), Some("2".to_owned()))).into();

        sort_out(&backups.iter().collect::<Vec<_>>(), keep, &nanos)
            .iter()
            .map(|fate| match fate {
                Fate::Stays => "stays".to_owned(),
                Fate::Kept(nanos) => nanos.join("+"),
                Fate::Goes => "goes".to_owned(),
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn files(computer: &str, made_at: &str) -> NanoFiles {
        NanoFiles {
            made_at: made_at.to_owned(),
            computer: Some(computer.to_owned()),
        }
    }

    #[test]
    fn the_last_files_of_a_nano_are_never_deleted() {
        assert_eq!(fates(1, &["a21 b21", "a21 b21", "a21"]), "stays goes goes");
        // They're gone, or somewhere else...
        assert_eq!(fates(2, &["a21", "a21", "a21 b21", "a21 b21"]), "stays stays b goes");
        assert_eq!(fates(1, &["", "", "a21", "a21 b21", "b21"]), "stays goes a b goes");
        // They were lost once, twice and more often...
        assert_eq!(fates(1, &["a22", "a22", "a21", "a21"]), "stays goes a goes");
        assert_eq!(fates(1, &["a23", "a22", "a22", "a21", "a21"]), "stays a goes a goes");
        assert_eq!(fates(1, &["a24", "a23", "a22", "a21"]), "stays a goes a");
        // What was lost before a reset doesn't matter any more...
        assert_eq!(fates(1, &["a23", "a12", "a11"]), "stays goes goes");
        assert_eq!(fates(1, &["", "a12", "a11"]), "stays a goes");
        // Someone deleted it...
        assert_eq!(fates(1, &["a21", "a21 x21"]), "stays goes");
    }

    /// Numbers that look like chance, and are the same every time.
    struct Dice(u64);

    impl Dice {
        fn roll(&mut self, sides: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 % sides
        }
    }

    /// A made-up nano, with what must still be there written down as it happens.
    #[derive(Default)]
    struct Lived {
        computer: u64,
        /// The volume its files are in, unless they're gone.
        volume: Option<u64>,
        is_elsewhere: bool,
        is_deleted: bool,
        /// The backup with the files it lost last, and the one with those it lost first.
        latest: Option<u64>,
        first: Option<u64>,
        /// Someone deleted the first one, and the oldest that's left counts instead, whichever that is.
        first_was_deleted: bool,
    }

    #[test]
    fn whatever_happens_the_newest_with_lost_files_is_there() {
        const NAMES: [&str; 2] = ["a", "b"];
        let mut losses_with_backup = 0;

        for seed in 1..=600_u64 {
            let mut dice = Dice(seed * 0x9E37_79B9);
            let keep = usize::try_from(1 + seed % 5).expect("a few");
            let mut nanos = NAMES.map(|_| Lived::default());
            // The newest first...
            let mut backups: Vec<(u64, BTreeMap<String, NanoFiles>)> = Vec::new();
            let mut last_made = 0;

            for step in 1..=150_u64 {
                let which = usize::from(dice.roll(2) == 1);
                let (name, nano) = (NAMES[which], &mut nanos[which]);

                match dice.roll(24) {
                    // It starts, with new files if it has none...
                    0..5 => nano.volume = Some(nano.volume.unwrap_or(step)),
                    // A loss, or Docker's folder that was moved. Often it goes on before the next backup...
                    5..8 => {
                        let lost = nano.volume.take().and_then(|volume| {
                            let lost = files(&nano.computer.to_string(), &volume.to_string());

                            backups.iter().find(|(_, had)| had.get(name) == Some(&lost))
                        });

                        if let Some((id, _)) = lost {
                            losses_with_backup += 1;
                            nano.latest = Some(*id);
                            nano.first = nano.first.or(nano.latest.filter(|_| !nano.first_was_deleted));
                        }

                        nano.volume = (dice.roll(3) > 0).then_some(step);
                    }
                    // A reset...
                    8 => {
                        *nano = Lived {
                            computer: step,
                            is_elsewhere: nano.is_elsewhere,
                            is_deleted: nano.is_deleted,
                            ..Lived::default()
                        };
                    }
                    // A restore, which can leave them the files they have...
                    9 if dice.roll(3) == 0 => {
                        for files in backups.iter_mut().flat_map(|(_, had)| had.values_mut()) {
                            files.computer = None;
                        }

                        for nano in &mut nanos {
                            (nano.latest, nano.first, nano.first_was_deleted) = (None, None, false);

                            if dice.roll(2) == 0 {
                                nano.volume = Some(step);
                            }
                        }
                    }
                    10 => nano.is_elsewhere = !nano.is_elsewhere,
                    // Someone deletes a backup...
                    11 if !backups.is_empty() => {
                        let count = u64::try_from(backups.len()).expect("a few");
                        let index = usize::try_from(dice.roll(count)).expect("one of them");
                        let (id, _) = backups.remove(index);

                        for nano in &mut nanos {
                            if nano.first == Some(id) {
                                (nano.first, nano.first_was_deleted) = (None, true);
                            }

                            nano.latest = nano.latest.filter(|latest| *latest != id);
                        }
                    }
                    12 if dice.roll(10) == 0 => nano.is_deleted = true,
                    12.. => {
                        let had = NAMES.iter().zip(&nanos).filter_map(|(name, nano)| {
                            let volume = nano.volume.filter(|_| !nano.is_elsewhere && !nano.is_deleted)?;

                            Some((
                                (*name).to_owned(),
                                files(&nano.computer.to_string(), &volume.to_string()),
                            ))
                        });
                        backups.insert(0, (step, had.collect()));
                        last_made = step;
                    }
                    _ => {}
                }

                if last_made != step {
                    continue;
                }

                let there_are: BTreeMap<_, _> = NAMES
                    .iter()
                    .zip(&nanos)
                    .filter(|(_, nano)| !nano.is_deleted)
                    .map(|(name, nano)| ((*name).to_owned(), Some(nano.computer.to_string())))
                    .collect();
                let had: Vec<_> = backups.iter().map(|(_, had)| had).collect();
                let fates = sort_out(&had, keep, &there_are);
                let at = format!("seed {seed}, step {step}: {backups:?} {fates:?}");
                let newest = NAMES.map(|name| {
                    let newest = backups.iter().find(|(_, had)| had.contains_key(name));

                    newest.map(|(id, _)| *id)
                });
                assert!(fates.iter().take(keep).all(|fate| *fate == Fate::Stays), "{at}");

                let mut fates = fates.into_iter();
                let mut kept = [0; 2];
                backups.retain(|_| match fates.next() {
                    Some(Fate::Kept(needed)) => {
                        for (count, name) in kept.iter_mut().zip(NAMES) {
                            *count += usize::from(needed.iter().any(|nano| nano == name));
                        }

                        true
                    }
                    fate => fate == Some(Fate::Stays),
                });

                assert!(kept.iter().all(|kept| *kept <= 3), "{at}");
                assert!(backups.len() <= keep + kept.iter().sum::<usize>(), "{at}");

                for (nano, newest) in nanos.iter().zip(newest).filter(|(nano, _)| !nano.is_deleted) {
                    for needed in [newest, nano.latest, nano.first].into_iter().flatten() {
                        assert!(backups.iter().any(|(id, _)| *id == needed), "{needed} of {at}");
                    }
                }
            }
        }

        assert!(losses_with_backup > 1000, "{losses_with_backup}");
    }
}
