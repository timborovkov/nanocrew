use laravel::db::{self, Json};
use laravel::model::{create, update};
use laravel::time::tz::TimeZone;
use laravel::time::{SignedDuration, Timestamp};

use crate::actions::{routine_runs, webhooks};
use crate::models::{BadSchedule, MIN_MINUTES, Nano, OnBehalf, Person, Routine, Schedule, User, When};
use crate::services::feed::Feed;

/// How many routines one nano can have. Reminders that are over don't count.
pub const MAX_ROUTINES: usize = 25;

/// How many of those are kept to look back at.
const MAX_OVER: usize = 10;

/// The least time between two things that runs of routines planned, so they can't keep a nano busy.
pub const GAP: SignedDuration = SignedDuration::from_mins(MIN_MINUTES as i64);

/// Who saves a routine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Author {
    Owner,
    Nano {
        /// During a run of a routine, so nobody asked for it just now.
        in_routine: bool,
        /// After outside content came in.
        after_outside: bool,
        /// Its owner saw exactly this and said yes.
        approved: bool,
        /// Because another nano asked for it.
        on_behalf: Option<OnBehalf>,
    },
}

impl Author {
    fn is_nano(&self) -> bool {
        matches!(self, Self::Nano { .. })
    }

    fn is_marked(&self) -> bool {
        matches!(
            self,
            Self::Nano {
                after_outside: true,
                approved: false,
                ..
            }
        )
    }

    /// Whether a text is marked once they've rewritten it. Whatever a nano makes of one from outside
    /// still comes from there, until the owner writes it or says yes to it.
    fn marks(&self, was_marked: bool) -> bool {
        self.is_marked() || was_marked && matches!(self, Self::Nano { approved: false, .. })
    }

    /// Who a routine is for once they've changed it. The owner makes it their own with new words.
    fn keeps(self, on_behalf: Option<Json<OnBehalf>>, is_rewritten: bool) -> Option<Json<OnBehalf>> {
        match self {
            Self::Owner => on_behalf.filter(|_| !is_rewritten),
            Self::Nano { on_behalf: now, .. } => match (now, on_behalf) {
                // Whoever asked last shaped it last, but nobody makes it freer than it was...
                (Some(now), Some(before)) => Some(Json(OnBehalf {
                    mode: now.mode.stricter(before.mode),
                    ..now
                })),
                (now, before) => now.map(Json).or(before),
            },
        }
    }

    fn in_routine(&self) -> bool {
        matches!(self, Self::Nano { in_routine: true, .. })
    }
}

/// What to change about a routine. `None` leaves a part alone.
#[derive(Default)]
pub struct Change {
    pub name: Option<String>,
    pub instruction: Option<String>,
    pub when: Option<When>,
    pub active: Option<bool>,
    pub to_telegram: Option<bool>,
}

impl Change {
    pub fn only_pauses(&self) -> bool {
        matches!(
            self,
            Self {
                name: None,
                instruction: None,
                when: None,
                active: Some(false),
                to_telegram: None,
            }
        )
    }
}

/// How saving a routine went.
pub enum Saved {
    Done(Box<Routine>),
    /// The nano has as many as it can have.
    Full,
    Refused(BadSchedule),
}

/// A nano's routines, oldest first.
pub async fn of(nano_id: u64) -> laravel::Result<Vec<Routine>> {
    Routine::query()
        .filter(Routine::nano_id.eq(nano_id))
        .order_by(Routine::id.asc())
        .get()
        .await
}

/// The timezone a person's routines go by.
pub async fn zone(person: impl Into<Person>) -> laravel::Result<TimeZone> {
    Ok(User::find_or_fail(person.into().id()).await?.zone())
}

/// Save a new routine. It's this person's: its runs use their accounts and rules, and its times are
/// in their timezone.
pub async fn add(
    nano: &Nano,
    person: impl Into<Person>,
    name: &str,
    instruction: &str,
    when: &When,
    by: Author,
) -> laravel::Result<Saved> {
    let person = person.into();
    let now = laravel::now().timestamp();

    let saved = db::transaction(async |_tx| {
        let zone = zone(person).await?;
        let schedule = match when.read(&zone, now) {
            Ok(schedule) => schedule,
            Err(refused) => return Ok(Saved::Refused(refused)),
        };
        let archived = Nano::find_or_fail(nano.id).await?.archived_at.is_some();
        let next = match first_time(&schedule, &zone, now, &by, nano.id, None).await? {
            Ok(next) => next.filter(|_| !archived),
            Err(refused) => return Ok(Saved::Refused(refused)),
        };

        if !make_room(nano.id, now).await? {
            return Ok(Saved::Full);
        }

        let routine = create!(Routine {
            user_id: person.id(),
            nano_id: nano.id,
            name: name.trim(),
            instruction: instruction.trim(),
            written_by_nano: by.is_nano(),
            written_after_outside: by.is_marked(),
            named_after_outside: by.is_marked(),
            next_run_at: next,
            planned_by_run: by.in_routine(),
            on_behalf: by.keeps(None, true),
            schedule: schedule,
            active: true,
        })
        .await?;

        Ok(Saved::Done(Box::new(routine)))
    })
    .await?;

    announce(nano.id).await?;

    Ok(saved)
}

/// Change a routine for this person. All they can do with someone else's is pause it.
pub async fn change(
    routine: &Routine,
    person: impl Into<Person>,
    change: &Change,
    by: Author,
) -> laravel::Result<Saved> {
    let (person, now) = (person.into(), laravel::now().timestamp());

    let saved = db::transaction(async |_tx| {
        let mut routine = Routine::find_or_fail(routine.id).await?;

        // Someone may have taken it over a moment ago...
        laravel::abort_unless(Person::from(&routine) == person || change.only_pauses(), 404)?;

        let zone = zone(&routine).await?;
        let archived = Nano::find_or_fail(routine.nano_id).await?.archived_at.is_some();

        let schedule = match change.when.as_ref().map(|when| when.read(&zone, now)) {
            Some(Ok(schedule)) => Some(schedule),
            Some(Err(refused)) => return Ok(Saved::Refused(refused)),
            None => None,
        };
        let rescheduled = schedule.is_some();
        let schedule = schedule.unwrap_or_else(|| routine.schedule.clone());
        // A new time is all it takes to set a reminder again...
        let again = rescheduled && routine.schedule.is_over(now);
        let active = change.active.unwrap_or(routine.active || again);
        let resumed = active && !routine.active;
        let paused = !active && routine.active;
        let planned = active && (resumed || rescheduled);

        if resumed && routine.webhook_id.is_none() && schedule.is_over(now) {
            return Ok(Saved::Refused(BadSchedule {
                field: "at",
                message: "That time has passed. Choose a new one.",
            }));
        }

        // Saving anything else doesn't disturb when it's due...
        let next = if !active || archived {
            None
        } else if planned {
            match first_time(&schedule, &zone, now, &by, routine.nano_id, Some(routine.id)).await? {
                Ok(next) => next,
                Err(refused) => return Ok(Saved::Refused(refused)),
            }
        } else {
            routine.next_run_at
        };
        let name = change.name.as_deref().unwrap_or(&routine.name).trim().to_owned();
        let instruction = change
            .instruction
            .as_deref()
            .unwrap_or(&routine.instruction)
            .trim()
            .to_owned();
        // The same text is still by whoever wrote it first...
        let (by_nano, after_outside) = if instruction == routine.instruction {
            (routine.written_by_nano, routine.written_after_outside)
        } else {
            (by.is_nano(), by.marks(routine.written_after_outside))
        };
        let named_after_outside = if name == routine.name {
            routine.named_after_outside
        } else {
            by.marks(routine.named_after_outside)
        };
        let by_run = if planned {
            by.in_routine()
        } else {
            routine.planned_by_run
        };
        let on_behalf = by
            .clone()
            .keeps(routine.on_behalf.clone(), instruction != routine.instruction);
        let failures = if resumed { 0 } else { routine.failures };
        let to_telegram = change.to_telegram.unwrap_or(routine.to_telegram);
        let moved = routine.schedule.is_once() && schedule != routine.schedule;

        update!(routine {
            name: name,
            instruction: instruction,
            written_by_nano: by_nano,
            written_after_outside: after_outside,
            named_after_outside: named_after_outside,
            schedule: schedule,
            active: active,
            next_run_at: next,
            planned_by_run: by_run,
            on_behalf: on_behalf,
            failures: failures,
            to_telegram: to_telegram,
        })
        .await?;

        if paused {
            routine_runs::call_off(routine.id).await?;
        } else {
            if moved {
                routine_runs::forget_due(routine.id).await?;
            }

            routine_runs::revise(&routine).await?;
        }

        Ok(Saved::Done(Box::new(routine)))
    })
    .await?;

    announce(routine.nano_id).await?;

    Ok(saved)
}

/// Make someone else's routine this person's, so it uses their accounts and rules and goes by their
/// timezone.
pub async fn take_over(routine: &Routine, person: impl Into<Person>) -> laravel::Result<()> {
    let (person, now) = (person.into(), laravel::now().timestamp());

    db::transaction(async |_tx| {
        let mut routine = Routine::find_or_fail(routine.id).await?;

        if Person::from(&routine) == person {
            return Ok(());
        }

        hand_over(&mut routine, person, now).await
    })
    .await?;

    announce(routine.nano_id).await
}

/// Give someone's routine to the owner of the space they leave. It stays paused until that person has
/// looked at it. Call it in the transaction that takes them out.
pub async fn inherit(mut routine: Routine, heir: Person) -> laravel::Result<()> {
    hand_over(&mut routine, heir, laravel::now().timestamp()).await?;

    update!(routine {
        active: false,
        next_run_at: None::<Timestamp>,
    })
    .await
}

/// Call it in a transaction. The words were someone else's, so they only count as this person's once
/// they've checked or rewritten them. Whoever had the key of its webhook got it from someone else.
async fn hand_over(routine: &mut Routine, person: Person, now: Timestamp) -> laravel::Result<()> {
    // What's in the queue would still be for the one who had it...
    routine_runs::call_off(routine.id).await?;

    let next = match routine.next_run_at {
        Some(_) if routine.schedule.follows_the_clock() => routine.schedule.next(None, &zone(person).await?, now),
        next => next,
    };
    let active = routine.active && (next.is_some() || !routine.schedule.is_over(now));

    update!(routine {
        user_id: person.id(),
        written_after_outside: true,
        named_after_outside: true,
        webhook_id: None::<String>,
        encrypted_webhook_key: None::<String>,
        next_run_at: next,
        active: active,
        failures: 0_u32,
        // Whether it goes to their Telegram is theirs to choose...
        to_telegram: false,
    })
    .await
}

/// Take a routine's marks away, now that its owner says it looks right. That only counts for what they
/// saw, so it returns false if it says something else by now.
pub async fn vouch(routine: &Routine, name: &str, instruction: &str) -> laravel::Result<bool> {
    let vouched = db::transaction(async |_tx| {
        let mut routine = Routine::find_or_fail(routine.id).await?;

        if (routine.name.as_str(), routine.instruction.as_str()) != (name, instruction) {
            return Ok(false);
        }

        update!(routine {
            written_after_outside: false,
            named_after_outside: false,
            on_behalf: None::<Json<OnBehalf>>,
        })
        .await?;
        routine_runs::revise(&routine).await?;

        Ok(true)
    })
    .await?;

    announce(routine.nano_id).await?;

    Ok(vouched)
}

/// When a routine that was just planned runs first.
///
/// A run of a routine can't plan another to start sooner than any routine may run again. Nor can it
/// fill the time in between with reminders.
async fn first_time(
    schedule: &Schedule,
    zone: &TimeZone,
    now: Timestamp,
    by: &Author,
    nano_id: u64,
    routine_id: Option<u64>,
) -> laravel::Result<Result<Option<Timestamp>, BadSchedule>> {
    let next = schedule.next(None, zone, now);
    let earliest = now + GAP;

    let Some(at) = next.filter(|_| by.in_routine()) else {
        return Ok(Ok(next));
    };

    if !schedule.is_once() {
        return Ok(Ok(if at < earliest {
            schedule.next(None, zone, earliest)
        } else {
            next
        }));
    }

    if at < earliest {
        return Ok(Err(BadSchedule {
            field: "at",
            message: "While a routine runs, choose a time at least 5 minutes from now.",
        }));
    }

    let crowded = of(nano_id)
        .await?
        .iter()
        .filter(|other| other.planned_by_run && Some(other.id) != routine_id)
        .filter_map(|other| other.next_run_at)
        .any(|other| other.duration_since(at).abs() < GAP);

    Ok(if crowded {
        Err(BadSchedule {
            field: "at",
            message: "A routine already planned something within 5 minutes of that. Choose another time.",
        })
    } else {
        Ok(next)
    })
}

/// Delete a routine. A run that's going carries on, unless it's stopped first.
pub async fn remove(routine: Routine) -> laravel::Result<()> {
    let nano_id = routine.nano_id;

    db::transaction(async |_tx| {
        routine_runs::call_off(routine.id).await?;
        routine.delete().await
    })
    .await?;

    announce(nano_id).await
}

/// Give a routine a webhook, or give the one it has a new key. The key is never shown again.
pub async fn open_webhook(routine: &Routine) -> laravel::Result<webhooks::Opened> {
    let now = laravel::now().timestamp();

    let opened = db::transaction(async |_tx| {
        let mut routine = Routine::find_or_fail(routine.id).await?;
        let opened = webhooks::Opened::new(routine.webhook_id.clone(), routine.webhook_version + 1);
        // A reminder that's over has a use again. One that was paused stays that way...
        let revived = routine.webhook_id.is_none() && !routine.active && routine.schedule.is_over(now);
        let failures = if revived { 0 } else { routine.failures };
        let active = routine.active || revived;

        update!(routine {
            webhook_id: Some(opened.id.clone()),
            encrypted_webhook_key: Some(opened.encrypted_key()?),
            webhook_version: opened.version,
            active: active,
            failures: failures,
        })
        .await?;

        Ok(opened)
    })
    .await?;

    announce(routine.nano_id).await?;

    Ok(opened)
}

pub async fn close_webhook(routine: &Routine) -> laravel::Result<()> {
    let now = laravel::now().timestamp();

    db::transaction(async |_tx| {
        let mut routine = Routine::find_or_fail(routine.id).await?;
        // Without it, nothing can start a reminder whose time has passed. One that's due still runs...
        let active = routine.active && (routine.next_run_at.is_some() || !routine.schedule.is_over(now));

        update!(routine {
            webhook_id: None::<String>,
            encrypted_webhook_key: None::<String>,
            active: active,
        })
        .await
    })
    .await?;

    announce(routine.nano_id).await
}

/// Forget when an archived nano's routines are due. Call it in the transaction that archives it.
pub async fn set_aside(nano: &Nano) -> laravel::Result<()> {
    update!(Routine::query().filter(Routine::nano_id.eq(nano.id)) {
        next_run_at: None::<Timestamp>,
    })
    .await?;

    Ok(())
}

/// Plan a restored nano's routines again, from now. What it missed in the archive is gone.
pub async fn take_up(nano: &Nano) -> laravel::Result<()> {
    for routine in of(nano.id).await? {
        let zone = zone(&routine).await?;
        plan(routine, &zone, laravel::now().timestamp()).await?;
    }

    Ok(())
}

/// Change someone's timezone, and move their routines along with it.
///
/// A timezone the browser reports only counts while they have none.
pub async fn move_to(user: &User, timezone: &str, detected: bool) -> laravel::Result<()> {
    db::transaction(async |_tx| {
        let mut user = User::find_or_fail(user.id).await?;

        if user.timezone.as_deref() == Some(timezone) || detected && user.timezone.is_some() {
            return Ok(());
        }

        update!(user {
            timezone: Some(timezone.to_owned())
        })
        .await?;

        let planned = Routine::query()
            .filter(Routine::user_id.eq(user.id))
            .filter(!Routine::next_run_at.is_null())
            .get()
            .await?;

        for routine in planned {
            if routine.schedule.follows_the_clock() {
                plan(routine, &user.zone(), laravel::now().timestamp()).await?;
            }
        }

        Ok(())
    })
    .await?;

    laravel::resolve::<Feed>().await?.person_changed(user);

    Ok(())
}

async fn plan(mut routine: Routine, zone: &TimeZone, now: Timestamp) -> laravel::Result<()> {
    if !routine.active {
        return Ok(());
    }

    let next = routine.schedule.next(None, zone, now);
    let active = routine.webhook_id.is_some() || !routine.schedule.is_over(now);

    update!(routine {
        next_run_at: next,
        active: active,
    })
    .await
}

/// Make sure there's room for one more, and clear out the oldest reminders that are over.
async fn make_room(nano_id: u64, now: Timestamp) -> laravel::Result<bool> {
    let (over, current): (Vec<_>, Vec<_>) = of(nano_id)
        .await?
        .into_iter()
        .partition(|routine| !routine.active && routine.webhook_id.is_none() && routine.schedule.is_over(now));
    let extra = over.len().saturating_sub(MAX_OVER);

    for routine in over.into_iter().take(extra) {
        routine.delete().await?;
    }

    Ok(current.len() < MAX_ROUTINES)
}

pub async fn announce(nano_id: u64) -> laravel::Result<()> {
    if let Some(nano) = Nano::find(nano_id).await? {
        laravel::resolve::<Feed>().await?.changed(&nano);
    }

    Ok(())
}
