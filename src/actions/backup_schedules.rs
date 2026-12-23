//! Backups the server makes, by a schedule or when whoever runs the install asks.
//!
//! `backups` makes the file. This decides when, writes down how it went, deletes old ones and says when they
//! stop working.

use std::collections::BTreeMap;
use std::sync::Arc;

use laravel::db::{self, DatabaseManager, Json};
use laravel::model::{create, update};
use laravel::task;
use laravel::time::Timestamp;
use laravel::time::tz::TimeZone;
use serde::Serialize;

use super::backups::{self, Backup, FromServer, Making, Saved};
use super::{notices, places, spaces};
use crate::models::{BackupRun, BackupSchedule, BackupStatus, BadSchedule, Nano, Place, User};
use crate::services::backing_up::{BackingUp, Progress, Turn};
use crate::services::feed::Feed;
use crate::services::sandbox::{NotPacked, Unread};

/// The page about them.
pub const PAGE: &str = "/settings/backups";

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
        .order_by(BackupRun::updated_at.desc())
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
    let mut notes = made.warnings.clone();

    if !made.missing.is_empty() {
        notes.insert(0, missing(&made.missing).await?);
    }

    update!(run {
        file: made.path.file_name().map(|name| name.to_string_lossy().into_owned()),
        bytes: Some(made.bytes),
        checksum: made.checksum.clone(),
        nanos: Json(made.nanos.clone()),
        missing: Json(made.missing.clone()),
        notes: Json(notes),
    })
    .await
}

/// What to say about nanos that should have files here, and don't.
async fn missing(nanos: &[String]) -> laravel::Result<String> {
    Ok(format!(
        "It doesn’t have the files of {}, because they’re gone from this machine. Older backups may still have them.",
        named(nanos, User::installer().await?.as_ref()).await?
    ))
}

async fn finish(mut run: BackupRun, made: laravel::Result<()>) -> laravel::Result<()> {
    if let Err(error) = made {
        return failed(run, &error).await;
    }

    // Those the last one missed too are no news...
    let known = if run.automatic {
        ours().await?.into_iter().next().map(|last| last.missing.0)
    } else {
        None
    };
    let known = known.unwrap_or_default();
    let is_news = run.automatic && run.missing.0.iter().any(|nano| !known.contains(nano));

    db::transaction(async |_tx| {
        update!(run {
            status: BackupStatus::Done
        })
        .await?;

        if is_news && let Some(user) = User::installer().await? {
            notices::backup_misses_files(&user, &missing(&run.missing.0).await?).await?;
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
    /// It isn't, but it's the newest with the files these nanos had.
    Kept(Vec<String>),
    Goes,
}

/// Decide about these backups, the newest first, each with the nanos whose files it has. A nano counts for as
/// long as it's there. When its files are gone or somewhere else, or it had to start with new ones, the last
/// backup with the old ones is all that's left of them.
fn sort_out<'a>(
    backups: impl Iterator<Item = &'a BTreeMap<String, String>>,
    keep: usize,
    is_living: impl Fn(&str) -> bool,
) -> Vec<Fate> {
    // The newest files of each nano, and whether some from before those are in one that stays...
    let mut seen: BTreeMap<&str, (&str, bool)> = BTreeMap::new();
    let mut fates = Vec::new();

    for (index, nanos) in backups.enumerate() {
        let mut needed = Vec::new();

        for (nano, made_at) in nanos.iter().filter(|(nano, _)| is_living(nano)) {
            match seen.get(nano.as_str()) {
                None => {
                    seen.insert(nano, (made_at, false));
                }
                Some((newest, false)) if newest != made_at => {
                    seen.insert(nano, (newest, true));
                }
                Some(_) => continue,
            }

            needed.push(nano.clone());
        }

        fates.push(if index < keep {
            Fate::Stays
        } else if needed.is_empty() {
            Fate::Goes
        } else {
            Fate::Kept(needed)
        });
    }

    fates
}

/// The automatic backups that are still there, the newest first, with what becomes of each.
async fn fates(saved: &[Saved], keep: u32) -> laravel::Result<Vec<(BackupRun, Fate)>> {
    let mut runs = ours().await?;
    runs.retain(|run| saved.iter().any(|saved| is_of(run, saved)));

    let living = living().await?;
    let keep = usize::try_from(keep)?.max(1);
    let fates = sort_out(runs.iter().map(|run| &run.nanos.0), keep, |nano| {
        living.contains_key(nano)
    });

    Ok(runs.into_iter().zip(fates).collect())
}

/// Make room, right after an automatic backup worked. Whatever the schedule here didn't make stays: those by
/// hand, copies from elsewhere, and those from after the backup this install was restored from.
async fn delete_old() -> laravel::Result<()> {
    let Some(schedule) = BackupSchedule::query().first().await? else {
        return Ok(());
    };
    let saved = task::spawn_blocking(backups::saved).await??;

    // The page shows how the last one went, also once someone has moved it...
    for run in ours().await?.into_iter().skip(1) {
        if !saved.iter().any(|saved| is_of(&run, saved)) {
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

    /// `a1` is the first place nano `a` had for its files, and `a2` one that was made after that was gone.
    fn fates(keep: usize, backups: &[&str]) -> String {
        let backups: Vec<BTreeMap<String, String>> = backups
            .iter()
            .map(|nanos| {
                nanos
                    .split_whitespace()
                    .map(|nano| (nano[..1].to_owned(), nano[1..].to_owned()))
                    .collect()
            })
            .collect();

        sort_out(backups.iter(), keep, |nano| nano != "x")
            .iter()
            .map(|fate| match fate {
                Fate::Stays => "stays".to_owned(),
                Fate::Kept(nanos) => nanos.join("+"),
                Fate::Goes => "goes".to_owned(),
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn the_last_files_of_a_nano_are_never_deleted() {
        assert_eq!(fates(1, &["a1 b1", "a1 b1", "a1"]), "stays goes goes");
        // They're gone, or somewhere else...
        assert_eq!(fates(2, &["a1", "a1", "a1 b1", "a1 b1"]), "stays stays b goes");
        assert_eq!(fates(1, &["", "", "a1", "a1 b1", "b1"]), "stays goes a b goes");
        // It works again, with nothing in its new place...
        assert_eq!(fates(1, &["a2", "a2", "a1", "a1"]), "stays goes a goes");
        assert_eq!(fates(1, &["a3", "a2", "a1"]), "stays a goes");
        // Someone deleted it...
        assert_eq!(fates(1, &["a1", "a1 x1"]), "stays goes");
    }
}
