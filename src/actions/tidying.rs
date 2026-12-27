//! Tidying what a nano remembers, at night: a model merges what's there twice, rewrites what newer facts replaced
//! and drops what's over.
//!
//! One tidying is for one person and one nano. It only sees and changes what the nano wrote for that person, with
//! their model, because it's their provider that reads it and they who pay. It gets no chats at all, so nothing
//! private can get into a memory this way. What the model says is only a wish: `apply` decides what of it is done.

use std::collections::HashMap;

use laravel::db::{self, Json};
use laravel::model::{create, update};
use laravel::time::civil::time;
use laravel::time::tz::TimeZone;
use laravel::time::{SignedDuration, Timestamp, ToSpan};
use serde::Serialize;

use crate::actions::delegation::shortened;
use crate::actions::devices::Login;
use crate::actions::{memories, spaces, spending};
use crate::ai::tidier::{self, Wanted};
use crate::models::{Memory, Nano, Person, Tidied, Tidying, Untidied, User};

/// When a night begins, by the clock of whoever it's for. If the server is off then, it's done once it's back.
const HOUR: i8 = 3;

/// With fewer memories than this, there's nothing to tidy that would be worth a request.
const WORTH_IT: usize = 5;

/// How many texts one tidying may write.
const MAX_WRITTEN: usize = 10;

/// How many memories may go, merged ones too: a fifth of those it may change, within these.
const PART_RETIRED: usize = 5;
const MIN_RETIRED: usize = 2;
const MAX_RETIRED: usize = 20;

/// As long as one that a nano or a person writes.
const MAX_TEXT: usize = 1_000;
const MAX_WHY: usize = 200;

/// How long the memories from before can come back. After that, nothing keeps them.
const KEPT_FOR: SignedDuration = SignedDuration::from_hours(7 * 24);

/// How much one tidying may do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub written: usize,
    pub retired: usize,
}

impl Limits {
    /// For this many memories that it may change.
    fn of(count: usize) -> Self {
        Self {
            written: MAX_WRITTEN,
            retired: (count / PART_RETIRED).clamp(MIN_RETIRED, MAX_RETIRED),
        }
    }
}

/// Memories that may be tidied together.
///
/// What nobody checked is never in one pile with the rest. A stranger's words in it could steer what the model
/// makes of the others, and everything it writes would have to get the mark.
struct Pile {
    /// What the nano wrote for this person.
    free: Vec<Memory>,
    /// What the person wrote, or wants as it is (`Memory::settled`). The model only reads it.
    fixed: Vec<Memory>,
}

impl Pile {
    async fn of(nano_id: u64, person: Person, unchecked: bool) -> laravel::Result<Self> {
        let memories = Memory::query()
            .filter(Memory::nano_id.eq(nano_id))
            .filter(Memory::writer_id.eq(person.id()))
            .filter(Memory::unchecked.eq(unchecked))
            .order_by(Memory::id.asc())
            .get()
            .await?;
        let (free, fixed) = memories
            .into_iter()
            .partition(|memory| !memory.by_owner && !memory.settled);

        Ok(Self { free, fixed })
    }

    /// Whether everything in an earlier look at it is still there and says the same.
    fn still_has(&self, earlier: &Self) -> bool {
        earlier.all().all(|before| {
            self.all()
                .any(|memory| memory.id == before.id && memory.text == before.text)
        })
    }

    fn all(&self) -> impl Iterator<Item = &Memory> {
        self.free.iter().chain(&self.fixed)
    }

    fn has_changed(&self, since: Option<Timestamp>, until: Timestamp) -> bool {
        self.all()
            .any(|memory| since.is_none_or(|since| memory.updated_at > since) && memory.updated_at <= until)
    }
}

/// Have the next nano's memories tidied whose turn it is. Only one each time, so many nanos don't all ask at once.
pub async fn tidy_next() -> laravel::Result<()> {
    let people = User::query().filter(User::nanos_tidy_since.is_not_null()).get().await?;

    for user in people {
        let night = last_night(&user.zone(), laravel::now().timestamp())?;

        // Whoever just turned it on waits for the night...
        if user.nanos_tidy_since.is_none_or(|since| since > night) {
            continue;
        }

        for (nano_id, unchecked) in worth_a_look((&user).into()).await? {
            let nano = Nano::find_or_fail(nano_id).await?;

            match begin_if_due(&nano, (&user).into(), unchecked, night).await {
                Ok(Some((tidying, pile))) => return go_through(&nano, tidying, pile).await,
                Ok(None) => {}
                // One that can't is no reason to hold up the others...
                Err(error) => laravel::report(error),
            }
        }
    }

    Ok(())
}

/// Tidy what a nano remembers for someone who turned this on, whether or not it's time for that.
pub async fn tidy(nano: &Nano, person: impl Into<Person>) -> laravel::Result<()> {
    let person = person.into();

    for unchecked in [false, true] {
        let pile = Pile::of(nano.id, person, unchecked).await?;

        if !pile.free.is_empty() {
            go_through(nano, begin(nano, person, unchecked).await?, pile).await?;
        }
    }

    Ok(())
}

/// When the latest night began there.
fn last_night(zone: &TimeZone, now: Timestamp) -> laravel::Result<Timestamp> {
    let today = zone.to_datetime(now).date();
    let night = |date: laravel::time::civil::Date| {
        zone.to_ambiguous_timestamp(date.to_datetime(time(HOUR, 0, 0, 0)))
            .compatible()
    };
    let tonight = night(today)?;

    Ok(if tonight <= now {
        tonight
    } else {
        night(today.checked_sub(1.day())?)?
    })
}

/// The nanos that wrote enough for someone, and whether that's about what nobody checked.
async fn worth_a_look(person: Person) -> laravel::Result<Vec<(u64, bool)>> {
    let (user_id, least) = (person.id(), i64::try_from(WORTH_IT)?);

    db::query!(
        "SELECT memories.nano_id, memories.unchecked FROM memories
        JOIN nanos ON nanos.id = memories.nano_id AND nanos.archived_at IS NULL
        WHERE memories.writer_id = {user_id} AND NOT memories.by_owner AND NOT memories.settled
        GROUP BY memories.nano_id, memories.unchecked HAVING COUNT(*) >= {least}
        ORDER BY memories.nano_id, memories.unchecked"
    )
    .select_as()
    .await
}

/// Take tonight's turn, if there's something new since the last one.
async fn begin_if_due(
    nano: &Nano,
    person: Person,
    unchecked: bool,
    night: Timestamp,
) -> laravel::Result<Option<(Tidying, Pile)>> {
    db::transaction(async |_tx| {
        let earlier = Tidying::query()
            .filter(Tidying::nano_id.eq(nano.id))
            .filter(Tidying::user_id.eq(person.id()))
            .filter(Tidying::unchecked.eq(unchecked))
            .order_by(Tidying::id.desc());

        // Also when that one failed, or a model that never answers would cost something every minute...
        if earlier
            .clone()
            .first()
            .await?
            .is_some_and(|last| last.began_at >= night)
        {
            return Ok(None);
        }

        let last = earlier.filter(Tidying::ended_at.is_not_null()).first().await?;
        let pile = Pile::of(nano.id, person, unchecked).await?;

        if pile.free.len() < WORTH_IT
            || !pile.has_changed(last.map(|last| last.began_at), night)
            || spaces::role(person, nano.space_id).await?.is_none()
            || spending::hold_on(nano, person).await?.is_some()
        {
            return Ok(None);
        }

        Ok(Some((begin(nano, person, unchecked).await?, pile)))
    })
    .await
}

async fn begin(nano: &Nano, person: Person, unchecked: bool) -> laravel::Result<Tidying> {
    create!(Tidying {
        nano_id: nano.id,
        user_id: person.id(),
        unchecked: unchecked,
        began_at: laravel::now().timestamp(),
        changes: Json(Vec::new()),
    })
    .await
}

async fn go_through(nano: &Nano, tidying: Tidying, pile: Pile) -> laravel::Result<()> {
    let person = Person::from(&tidying);
    let limits = Limits::of(pile.free.len());

    match tidier::ask(nano, person, &pile.free, &pile.fixed, limits).await? {
        Some(wanted) => apply(nano, &tidying, pile, wanted, limits).await,
        None => {
            tracing::warn!(
                nano = nano.id,
                "a model's answer about tidying memories couldn't be read"
            );

            Ok(())
        }
    }
}

/// Do what the model wants, as far as it may. All of it and the journal are one save, so a crash leaves either
/// nothing or all of it.
async fn apply(nano: &Nano, tidying: &Tidying, seen: Pile, wanted: Vec<Wanted>, limits: Limits) -> laravel::Result<()> {
    let person = Person::from(tidying);

    db::transaction(async |_tx| {
        // Much can happen while a model thinks...
        let Some(mut tidying) = Tidying::find(tidying.id).await? else {
            return Ok(());
        };
        let user = User::find_or_fail(person.id()).await?;
        let is_wanted = user.nanos_tidy_since.is_some()
            && user.nanos_paused_at.is_none()
            && spaces::role(person, nano.space_id).await?.is_some();

        if !is_wanted {
            return Ok(());
        }

        let mut kept = memories::own(nano).await?;
        let pile = Pile::of(nano.id, person, tidying.unchecked).await?;
        // One may only go because another says the same, and that one may be gone or say something else by now...
        let may_drop = pile.still_has(&seen);
        // Whatever changed since then isn't what the model saw...
        let mut free: HashMap<u64, Memory> = pile
            .free
            .into_iter()
            .filter(|memory| {
                seen.free
                    .iter()
                    .any(|seen| seen.id == memory.id && seen.text == memory.text)
            })
            .map(|memory| (memory.id, memory))
            .collect();
        let (mut written, mut retired) = (0, 0);
        let mut changes = Vec::new();

        for change in wanted {
            let Some((ids, text, why)) = read(change) else {
                continue;
            };
            let goes = if text.is_some() { ids.len() - 1 } else { ids.len() };

            if (text.is_none() && !may_drop)
                || !ids.iter().all(|id| free.contains_key(id))
                || written + usize::from(text.is_some()) > limits.written
                || retired + goes > limits.retired
            {
                continue;
            }

            if let Some(text) = &text {
                let (from, others): (Vec<_>, Vec<_>) = kept.iter().partition(|memory| ids.contains(&memory.id));
                let size =
                    |memories: &[&Memory]| -> usize { memories.iter().map(|memory| memory.text.chars().count()).sum() };
                let after = text.chars().count();

                // It says that already, or another one does. Making it shorter always helps, even with too much...
                if (ids.len() == 1 && free[&ids[0]].text == *text)
                    || others.iter().any(|memory| memory.text == *text)
                    || (after > size(&from) && size(&others) + after > memories::MAX_CHARS)
                {
                    continue;
                }
            }

            let before: Vec<Memory> = ids.iter().filter_map(|id| free.remove(id)).collect();
            // It's as recent as the newest fact in it, not as this night...
            let latest = before.iter().map(|memory| memory.updated_at).max();

            changes.push(Tidied {
                why,
                before: before.iter().map(untidied).collect(),
                after: text.clone(),
            });
            written += usize::from(text.is_some());
            retired += goes;

            let mut before = before.into_iter();

            if let (Some(text), Some(latest)) = (text, latest)
                && let Some(mut memory) = before.next()
            {
                kept.iter_mut()
                    .filter(|kept| kept.id == memory.id)
                    .for_each(|kept| kept.text.clone_from(&text));
                update!(memory {
                    text: text,
                    updated_at: latest,
                })
                .await?;
            }

            for memory in before {
                kept.retain(|kept| kept.id != memory.id);
                memory.delete().await?;
            }
        }

        let has_changed = !changes.is_empty();
        update!(tidying {
            ended_at: Some(laravel::now().timestamp()),
            changes: Json(changes),
        })
        .await?;

        if has_changed {
            memories::announce(nano.space_id, Some(nano.id)).await?;
        }

        Ok(())
    })
    .await
}

/// The ids with the oldest first, the text and the reason, if all of that makes sense.
fn read(wanted: Wanted) -> Option<(Vec<u64>, Option<String>, String)> {
    let mut ids = wanted.from;
    ids.sort_unstable();
    ids.dedup();

    let text = wanted.text.map(|text| text.trim().to_owned());
    let why = wanted.why.trim();
    let fits = text
        .as_ref()
        .is_none_or(|text| !text.is_empty() && text.chars().count() <= MAX_TEXT);

    (fits && !ids.is_empty() && !why.is_empty()).then(|| (ids, text, shortened(why, MAX_WHY)))
}

fn untidied(memory: &Memory) -> Untidied {
    Untidied {
        id: memory.id,
        text: memory.text.clone(),
        created_at: memory.created_at,
        updated_at: memory.updated_at,
    }
}

/// How bringing memories back went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Restored {
    Done,
    /// It was too long ago.
    Gone,
    /// There's no room for them beside what was added since.
    Full,
}

/// Bring back the memories as they were before a tidying. Doing it twice changes nothing.
///
/// What changed since stays: someone may have corrected it, or said that it's right. The ones from before then come
/// back beside it, so nothing is lost and people see both. No tidying touches what came back.
pub async fn restore(tidying: &Tidying, by: &User, login: &Login) -> laravel::Result<Restored> {
    login
        .transaction(async || {
            let mut tidying = Tidying::find_or_fail(tidying.id).await?;

            if tidying.restored_at.is_some() {
                return Ok(Restored::Done);
            }

            if tidying.began_at <= kept_since() || tidying.changes.is_empty() {
                return Ok(Restored::Gone);
            }

            let nano = Nano::find_or_fail(tidying.nano_id).await?;
            let mut kept = memories::own(&nano).await?;
            let (mut undone, mut back, mut stayed) = (Vec::new(), Vec::new(), 0);

            for change in tidying.changes.iter() {
                let rewritten = change.before.first().map(|first| first.id);

                if let Some(at) = kept.iter().position(|memory| Some(memory.id) == rewritten) {
                    if is_untouched(&kept[at], &tidying, change) {
                        undone.push(kept.remove(at));
                    } else {
                        stayed += 1;
                    }
                }

                back.extend(change.before.iter().cloned());
            }

            // It may be there again already. Someone else's isn't the same, and neither is one that nobody checked...
            back.retain(|memory| {
                kept.iter().all(|kept| {
                    kept.text != memory.text
                        || kept.writer_id != tidying.user_id
                        || (kept.unchecked && !tidying.unchecked)
                })
            });
            let size: usize = back.iter().map(|memory| memory.text.chars().count()).sum();

            if memories::chars(&kept) + size > memories::MAX_CHARS {
                return Ok(Restored::Full);
            }

            for memory in undone {
                memory.delete().await?;
            }

            for memory in back {
                let is_free = kept.iter().all(|kept| kept.id != memory.id);
                bring_back(&nano, &tidying, memory, is_free).await?;
            }

            update!(tidying {
                restored_at: Some(laravel::now().timestamp()),
                restored_by: Some(by.id),
                stayed: stayed,
            })
            .await?;
            memories::announce(nano.space_id, Some(nano.id)).await?;

            Ok(Restored::Done)
        })
        .await
}

/// Whether a memory is still just what the tidying made of it.
fn is_untouched(memory: &Memory, tidying: &Tidying, change: &Tidied) -> bool {
    change.after.as_ref() == Some(&memory.text)
        && memory.writer_id == tidying.user_id
        && memory.unchecked == tidying.unchecked
        && !memory.by_owner
}

/// With its own ID if that's free, so an earlier tidying still finds it.
async fn bring_back(nano: &Nano, tidying: &Tidying, memory: Untidied, is_free: bool) -> laravel::Result<()> {
    let made = Memory::create()
        .space_id(nano.space_id)
        .writer_id(tidying.user_id)
        .nano_id(Some(nano.id))
        .author_id(Some(nano.id))
        .by_owner(false)
        .unchecked(tidying.unchecked)
        .settled(true)
        .text(memory.text)
        .created_at(memory.created_at)
        .updated_at(memory.updated_at);

    if is_free { made.id(memory.id) } else { made }.await?;

    Ok(())
}

/// A tidying, as the panel shows it.
#[derive(Serialize)]
pub struct Entry {
    id: u64,
    at: Timestamp,
    /// Whose memories and model it was, if that's someone other than whoever is looking.
    person: Option<String>,
    unchecked: bool,
    changes: Vec<Tidied>,
    /// When the memories from before are forgotten.
    until: Timestamp,
    restored_at: Option<Timestamp>,
    stayed: u32,
}

/// What was tidied lately in a nano's memory, newest first. Everyone in its space may read that memory, so this too.
pub async fn journal(nano: &Nano, viewer: impl Into<Person>) -> laravel::Result<Vec<Entry>> {
    let viewer = viewer.into();
    let mut tidyings = Tidying::query()
        .filter(Tidying::nano_id.eq(nano.id))
        .filter(Tidying::began_at.gt(kept_since()))
        .order_by(Tidying::id.desc())
        .get()
        .await?;
    tidyings.retain(|tidying| !tidying.changes.is_empty());
    let ids: Vec<u64> = tidyings.iter().map(|tidying| tidying.user_id).collect();
    let people = User::query().filter(User::id.is_in(ids)).get().await?;

    Ok(tidyings
        .into_iter()
        .map(|tidying| Entry {
            id: tidying.id,
            at: tidying.ended_at.unwrap_or(tidying.began_at),
            person: people
                .iter()
                .find(|user| user.id == tidying.user_id && user.id != viewer.id())
                .map(|user| user.name.clone()),
            unchecked: tidying.unchecked,
            changes: tidying.changes.0,
            until: tidying.began_at + KEPT_FOR,
            restored_at: tidying.restored_at,
            stayed: tidying.stayed,
        })
        .collect())
}

/// Whatever was tidied later than this can come back.
fn kept_since() -> Timestamp {
    laravel::now().timestamp() - KEPT_FOR
}

/// Forget what memories said before a tidying once it can't be brought back. When the last one was stays, so nothing
/// is tidied again without something new.
pub async fn forget_old() -> laravel::Result<()> {
    let since = kept_since();

    db::transaction(async |_tx| {
        db::query!(
            "DELETE FROM tidyings WHERE began_at <= {since} AND id NOT IN (
                SELECT MAX(id) FROM tidyings WHERE ended_at IS NOT NULL GROUP BY nano_id, user_id, unchecked
            )"
        )
        .delete()
        .await?;
        update!(Tidying::query().filter(Tidying::began_at.le(since)) {
            changes: Json(Vec::new()),
        })
        .await?;

        Ok(())
    })
    .await
}

/// Turn it on or off for all of someone's nanos.
pub async fn turn(user: &mut User, on: bool) -> laravel::Result<()> {
    // Another tab may have done it already, and since when it's on must not start anew...
    user.nanos_tidy_since = User::find_or_fail(user.id).await?.nanos_tidy_since;

    if on == user.nanos_tidy_since.is_some() {
        return Ok(());
    }

    update!(user {
        nanos_tidy_since: on.then(|| laravel::now().timestamp()),
    })
    .await
}
