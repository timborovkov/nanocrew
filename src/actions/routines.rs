use laravel::db::{self, Json};
use laravel::model::{create, update};
use laravel::time::tz::TimeZone;
use laravel::time::{SignedDuration, Timestamp};

use crate::actions::devices::Login;
use crate::actions::{backup_schedules, github_deliveries, routine_runs, skipped_events, webhooks};
use crate::models::{
    BadSchedule, GithubEvent, GithubEvents, Kind, MAX_TIMERS, MIN_MINUTES, Nano, OnBehalf, Person, Routine, Schedule,
    Timer, Timers, User, When, Whens, Words,
};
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
    /// It comes from another app, so its owner still has to read it. It starts paused.
    Import,
}

impl Author {
    fn is_nano(&self) -> bool {
        matches!(self, Self::Nano { .. })
    }

    fn is_marked(&self) -> bool {
        matches!(
            self,
            Self::Import
                | Self::Nano {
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
            Self::Owner | Self::Import => on_behalf.filter(|_| !is_rewritten),
            Self::Nano { on_behalf: now, .. } => match (now, on_behalf) {
                // Whoever asked last shaped it last, but nobody makes it freer than it was...
                (Some(now), Some(before)) => Some(Json(OnBehalf {
                    mode: now.mode.stricter(before.mode),
                    by_mail: now.by_mail || before.by_mail,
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

/// What starts a new routine, besides its owner.
#[derive(Default)]
pub struct Starts {
    pub when: Whens,
    /// What an event has to hold one of.
    pub only_when: Vec<String>,
    pub webhook: bool,
    /// What has to happen on GitHub.
    pub github: Vec<GithubEvent>,
    /// A command that says whether there's anything to do. See `routine_checks`.
    pub check: Option<String>,
    /// Until when it waits for something that happens once, as its person's local time.
    pub wait_until: Option<String>,
}

/// How something outside Nanocrew gets to start a routine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Door {
    Webhook,
    Github,
}

impl<T: Into<Whens>> From<T> for Starts {
    fn from(when: T) -> Self {
        Self {
            when: when.into(),
            ..Self::default()
        }
    }
}

/// What to change about a routine. `None` leaves a part alone.
#[derive(Default)]
pub struct Change {
    pub name: Option<String>,
    pub instruction: Option<String>,
    /// All its schedules, also those that stay.
    pub when: Option<Whens>,
    /// All the words an event needs one of.
    pub only_when: Option<Vec<String>>,
    /// Whether it has a webhook. Turning one on makes no key for it: see `make_key`.
    pub webhook: Option<bool>,
    /// Everything on GitHub that starts it. Nothing turns that off.
    pub github: Option<Vec<GithubEvent>>,
    /// An empty one takes it away.
    pub check: Option<String>,
    /// An empty one makes it go on for good.
    pub wait_until: Option<String>,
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
                only_when: None,
                webhook: None,
                github: None,
                check: None,
                wait_until: None,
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
    Refused(Refused),
}

/// Why something about a routine can't be used.
#[derive(Debug, PartialEq, Eq)]
pub struct Refused {
    /// Which field to fix, like `when.0.time`.
    pub field: String,
    pub message: &'static str,
}

impl Refused {
    fn at(index: usize, bad: &BadSchedule) -> Self {
        Self {
            field: format!("when.{index}.{}", bad.field),
            message: bad.message,
        }
    }

    fn field(field: &str, message: &'static str) -> Self {
        Self {
            field: field.to_owned(),
            message,
        }
    }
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
    starts: impl Into<Starts>,
    by: Author,
) -> laravel::Result<Saved> {
    let (person, starts) = (person.into(), starts.into());
    let now = laravel::now().timestamp();

    let saved = db::transaction(async |_tx| {
        let zone = zone(person).await?;
        let mut timers = match read(&starts.when, &Timers::default(), &zone, now) {
            Ok(timers) => timers,
            Err(refused) => return Ok(Saved::Refused(refused)),
        };
        let only_when = match Words::read(&starts.only_when) {
            Ok(words) => words,
            Err(message) => return Ok(Saved::Refused(Refused::field("only_when", message))),
        };
        let wait_until = match read_wait(starts.wait_until.as_deref().unwrap_or_default(), &zone, now, &by) {
            Ok(until) => until,
            Err(refused) => return Ok(Saved::Refused(refused)),
        };

        if wait_until.is_some() && timers.iter().next().is_none() && !starts.webhook && starts.github.is_empty() {
            return Ok(Saved::Refused(never_looks()));
        }

        let check = command(starts.check.as_deref().unwrap_or_default());
        let archived = Nano::find_or_fail(nano.id).await?.archived_at.is_some();
        let active = by != Author::Import;

        if active && let Err(refused) = set_times(&mut timers, &zone, now, &by, nano.id, None).await? {
            return Ok(Saved::Refused(refused));
        }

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
            words_after_outside: by.is_marked() && !only_when.is_empty(),
            only_when: only_when,
            webhook_id: starts.webhook.then(webhooks::address),
            github_id: (!starts.github.is_empty()).then(webhooks::address),
            github_events: GithubEvents::from(&*starts.github),
            events_after_outside: by.is_marked() && !starts.github.is_empty(),
            check_after_outside: by.is_marked() && check.is_some(),
            check_command: check,
            wait_until: wait_until,
            next_run_at: timers.first().filter(|_| active && !archived),
            planned_by_run: by.in_routine(),
            on_behalf: by.keeps(None, true),
            timers: timers,
            active: active,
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
    let saved = apply(routine.id, person.into(), change, by).await?;

    announce(routine.nano_id).await?;

    Ok(saved)
}

async fn apply(routine_id: u64, person: Person, change: &Change, by: Author) -> laravel::Result<Saved> {
    let now = laravel::now().timestamp();

    db::transaction(async |_tx| {
        let mut routine = Routine::find_or_fail(routine_id).await?;

        // Someone may have taken it over a moment ago...
        laravel::abort_unless(Person::from(&routine) == person || change.only_pauses(), 404)?;

        let zone = zone(&routine).await?;
        let archived = Nano::find_or_fail(routine.nano_id).await?.archived_at.is_some();
        let only_when = match change.only_when.as_deref().map(Words::read) {
            Some(Ok(words)) => words,
            Some(Err(message)) => return Ok(Saved::Refused(Refused::field("only_when", message))),
            None => routine.only_when.clone(),
        };

        let rescheduled = change.when.is_some();
        let mut timers = match &change.when {
            Some(when) => match read(when, &routine.timers, &zone, now) {
                Ok(timers) => timers,
                Err(refused) => return Ok(Saved::Refused(refused)),
            },
            None => routine.timers.clone(),
        };
        let github_events = match &change.github {
            Some(events) => GithubEvents::from(&**events),
            None => routine.github_events.clone(),
        };
        let address = |on: bool, id: &Option<String>| on.then(|| id.clone().unwrap_or_else(webhooks::address));
        let webhook_id = address(
            change.webhook.unwrap_or(routine.webhook_id.is_some()),
            &routine.webhook_id,
        );
        let github_id = address(!github_events.0.is_empty(), &routine.github_id);
        let takes_events = webhook_id.is_some() || github_id.is_some();
        let wait_until = match change.wait_until.as_deref() {
            // A form sends what was there before along with the rest...
            Some(text) if text.trim() != written_wait(&routine, &zone).unwrap_or_default() => {
                match read_wait(text, &zone, now, &by) {
                    Ok(until) => until,
                    Err(refused) => return Ok(Saved::Refused(refused)),
                }
            }
            _ => routine.wait_until,
        };
        let waits_anew = wait_until.is_some() && wait_until != routine.wait_until;
        let stopped_waiting = wait_until.is_none() && routine.wait_until.is_some();
        let check = match &change.check {
            Some(check) => command(check),
            None => routine.check_command.clone(),
        };
        let rechecked = check != routine.check_command;

        // A new time is all it takes to set a reminder again, or something else that can start it. One
        // that was paused stays that way...
        let is_over = routine.timers.are_over(now);
        let again =
            is_over && (rescheduled || takes_events && !routine.takes_events()) || routine.wait_over && waits_anew;
        let active = change.active.unwrap_or(routine.active || again);
        let resumed = active && !routine.active;
        let paused = !active && routine.active;
        // One that waits stops looking once it has failed too often...
        let looks_again = (waits_anew || rechecked || stopped_waiting) && routine.next_run_at.is_none();
        let planned = active && (resumed || rescheduled || looks_again);
        let wait_over = routine.wait_over && !waits_anew && !stopped_waiting && !resumed;
        let waits = wait_until.is_some() && !wait_over;
        let stays_on = takes_events || waits;

        if resumed && waits && wait_until.is_some_and(|until| until <= now) {
            return Ok(Saved::Refused(Refused::field(
                "wait_until",
                "That time has passed. Choose a new one.",
            )));
        }

        let has_way = |takes_events: bool, timers: &Timers| takes_events || timers.iter().next().is_some();

        if waits && !has_way(takes_events, &timers) && (waits_anew || has_way(routine.takes_events(), &routine.timers))
        {
            return Ok(Saved::Refused(never_looks()));
        }

        if resumed && !takes_events && timers.are_over(now) {
            let passed = BadSchedule {
                field: "at",
                message: "That time has passed. Choose a new one.",
            };

            return Ok(Saved::Refused(Refused::at(0, &passed)));
        }

        // Saving anything else doesn't disturb when it's due...
        let next = if !active || archived {
            timers.forget_times();

            None
        } else if planned {
            if routine.next_run_at.is_none() {
                timers.forget_times();
            }

            if let Err(refused) = set_times(&mut timers, &zone, now, &by, routine.nano_id, Some(routine.id)).await? {
                return Ok(Saved::Refused(refused));
            }

            timers.first()
        } else {
            routine.next_run_at
        };
        // Without events, nothing can start a reminder whose time has passed. One that's due still runs...
        let is_done = routine.stays_on() && !stays_on && next.is_none() && timers.are_over(now);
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
        let words_after_outside = if only_when == routine.only_when {
            routine.words_after_outside
        } else {
            // Without any, everything gets in, so taking them away counts too...
            by.marks(routine.words_after_outside)
        };
        let lets_in_more = github_events
            .0
            .iter()
            .any(|event| !routine.github_events.0.contains(event));
        let events_after_outside = if github_events.0.is_empty() {
            false
        } else if github_events == routine.github_events || by.is_nano() && !lets_in_more {
            routine.events_after_outside
        } else {
            by.marks(routine.events_after_outside)
        };
        let check_after_outside = if rechecked {
            check.is_some() && by.marks(routine.check_after_outside)
        } else {
            routine.check_after_outside
        };
        let by_run = if planned {
            by.in_routine()
        } else {
            routine.planned_by_run
        };
        let on_behalf = by
            .clone()
            .keeps(routine.on_behalf.clone(), instruction != routine.instruction);
        let failures = if resumed || rechecked || waits_anew || stopped_waiting {
            0
        } else {
            routine.failures
        };
        let to_telegram = change.to_telegram.unwrap_or(routine.to_telegram);
        // Its key goes with the address...
        let webhook_key = routine.encrypted_webhook_key.clone().filter(|_| webhook_id.is_some());
        let github_secret = routine.encrypted_github_secret.clone().filter(|_| github_id.is_some());
        let filtered = github_events != routine.github_events || only_when != routine.only_when;
        let moved = routine.timers.lost_reminder(&timers, now);

        update!(routine {
            name: name,
            instruction: instruction,
            written_by_nano: by_nano,
            written_after_outside: after_outside,
            named_after_outside: named_after_outside,
            only_when: only_when,
            words_after_outside: words_after_outside,
            timers: timers,
            active: active && !is_done,
            next_run_at: next,
            planned_by_run: by_run,
            encrypted_webhook_key: webhook_key,
            webhook_id: webhook_id,
            encrypted_github_secret: github_secret,
            github_id: github_id,
            github_events: github_events,
            events_after_outside: events_after_outside,
            check_command: check,
            check_after_outside: check_after_outside,
            wait_until: wait_until,
            wait_over: wait_over,
            on_behalf: on_behalf,
            failures: failures,
            to_telegram: to_telegram,
        })
        .await?;

        if paused {
            routine_runs::call_off(routine.id).await?;
        } else {
            if filtered {
                github_deliveries::sort_out(&routine).await?;
            }

            if let Some(due) = moved {
                routine_runs::forget_due(routine.id, due).await?;
            }

            if waits_anew || stopped_waiting {
                routine_runs::forget_late(routine.id).await?;
            }

            routine_runs::revise(&routine).await?;
        }

        Ok(Saved::Done(Box::new(routine)))
    })
    .await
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
/// they've checked or rewritten them. Whoever has the key of its webhook or GitHub got it from someone
/// else, so both close.
async fn hand_over(routine: &mut Routine, person: Person, now: Timestamp) -> laravel::Result<()> {
    // What's in the queue would still be for the one who had it...
    routine_runs::call_off(routine.id).await?;

    // What came in through its addresses was sent to that person...
    github_deliveries::forget_all(routine.id).await?;
    skipped_events::forget(routine.id).await?;

    let mut timers = routine.timers.clone();
    let next = match routine.next_run_at {
        Some(due) => {
            let first = timers.follow(&zone(person).await?, now);

            // One that doesn't go by the clock stays as it is, also when it's due and waits...
            if timers == routine.timers { Some(due) } else { first }
        }
        None => None,
    };
    let active = routine.active && (next.is_some() || routine.waits() || !timers.are_over(now));

    update!(routine {
        user_id: person.id(),
        written_after_outside: true,
        named_after_outside: true,
        words_after_outside: !routine.only_when.is_empty(),
        // The versions go up, so no page takes a key from before for a new one...
        webhook_id: None::<String>,
        encrypted_webhook_key: None::<String>,
        webhook_version: routine.webhook_version + 1,
        github_id: None::<String>,
        encrypted_github_secret: None::<String>,
        github_version: routine.github_version + 1,
        github_events: GithubEvents::default(),
        events_after_outside: false,
        check_after_outside: routine.check_command.is_some(),
        timers: timers,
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
pub async fn vouch(
    routine: &Routine,
    name: &str,
    instruction: &str,
    only_when: &[String],
    github_events: &[GithubEvent],
    check: Option<&str>,
) -> laravel::Result<bool> {
    let vouched = db::transaction(async |_tx| {
        let mut routine = Routine::find_or_fail(routine.id).await?;

        let says = (
            routine.name.as_str(),
            routine.instruction.as_str(),
            &*routine.only_when.0,
            &*routine.github_events.0,
            routine.check_command.as_deref(),
        );

        if says != (name, instruction, only_when, github_events, check) {
            return Ok(false);
        }

        update!(routine {
            written_after_outside: false,
            named_after_outside: false,
            words_after_outside: false,
            events_after_outside: false,
            check_after_outside: false,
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

fn command(text: &str) -> Option<String> {
    Some(text.trim()).filter(|text| !text.is_empty()).map(str::to_owned)
}

/// Until when a routine waits, as its person's local time.
pub fn written_wait(routine: &Routine, zone: &TimeZone) -> Option<String> {
    Schedule::Once {
        at: routine.wait_until?,
    }
    .written(zone)
    .at
}

/// Nothing if it's empty, and otherwise a time that hasn't passed.
fn read_wait(text: &str, zone: &TimeZone, now: Timestamp, by: &Author) -> Result<Option<Timestamp>, Refused> {
    if text.trim().is_empty() {
        return Ok(None);
    }

    let when = When {
        kind: Kind::Once,
        at: Some(text.to_owned()),
        ..When::default()
    };
    let at = match when.read(zone, now) {
        Ok(Schedule::Once { at }) => at,
        Ok(_) => return Ok(None),
        Err(bad) => return Err(Refused::field("wait_until", bad.message)),
    };

    if by.in_routine() && at < now + GAP {
        return Err(Refused::field(
            "wait_until",
            "While a routine runs, choose a time at least 5 minutes from now.",
        ));
    }

    Ok(Some(at))
}

fn never_looks() -> Refused {
    Refused::field(
        "wait_until",
        "Add a schedule or an event too, or nothing looks whether it has happened.",
    )
}

/// The schedules as they're written down. One that was there before stays as it is, so a change to
/// another doesn't start its interval over.
fn read(when: &Whens, before: &Timers, zone: &TimeZone, now: Timestamp) -> Result<Timers, Refused> {
    let mut timers = Vec::new();

    for (index, when) in when.each().enumerate() {
        if index == MAX_TIMERS {
            return Err(Refused::field("when", "A routine can have 5 schedules."));
        }

        let open = |timer: &&Timer| timer.next.is_some() || !timer.schedule.is_over(now);
        let same = before
            .iter()
            .filter(open)
            .find(|timer| timer.schedule.written(zone) == *when);

        if let Some(same) = same {
            timers.push(same.clone());
            continue;
        }

        let schedule = when.read(zone, now).map_err(|bad| Refused::at(index, &bad))?;
        let next = before
            .iter()
            .find(|timer| timer.schedule == schedule)
            .and_then(|timer| timer.next);

        timers.push(Timer { schedule, next });
    }

    Ok(Timers(timers))
}

/// Plan the schedules that have no time yet.
async fn set_times(
    timers: &mut Timers,
    zone: &TimeZone,
    now: Timestamp,
    by: &Author,
    nano_id: u64,
    routine_id: Option<u64>,
) -> laravel::Result<Result<(), Refused>> {
    for (index, timer) in timers.0.iter_mut().enumerate() {
        if timer.next.is_none() {
            match first_time(&timer.schedule, zone, now, by, nano_id, routine_id).await? {
                Ok(next) => timer.next = next,
                Err(bad) => return Ok(Err(Refused::at(index, &bad))),
            }
        }
    }

    timers.tidy(now);

    Ok(Ok(()))
}

/// When a schedule that was just planned is due first.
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
        .filter(|other| other.next_run_at.is_some())
        .flat_map(|other| other.timers.iter().filter_map(|timer| timer.next))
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

/// Give a routine's webhook or GitHub address a new key, and first the address if it has none. The key
/// is never shown again. Only an owner does this, so no nano ever sees one.
pub async fn make_key(
    routine: &Routine,
    person: impl Into<Person>,
    login: &Login,
    door: Door,
) -> laravel::Result<webhooks::Opened> {
    let opened = login
        .transaction(async || {
            let has_github = Routine::find_or_fail(routine.id).await?.github_id.is_some();
            let on = match door {
                Door::Webhook => Change {
                    webhook: Some(true),
                    ..Change::default()
                },
                Door::Github if !has_github => Change {
                    github: Some(GithubEvent::USUAL.to_vec()),
                    ..Change::default()
                },
                Door::Github => Change::default(),
            };

            let Saved::Done(mut routine) = apply(routine.id, person.into(), &on, Author::Owner).await? else {
                return Err(laravel::abort_with(422, "This routine can't be changed."));
            };

            let (id, version) = match door {
                Door::Webhook => (routine.webhook_id.clone(), routine.webhook_version),
                Door::Github => (routine.github_id.clone(), routine.github_version),
            };
            let opened = webhooks::Opened::new(id, version + 1);
            let key = Some(opened.encrypted_key()?);

            match door {
                Door::Webhook => {
                    update!(routine {
                        encrypted_webhook_key: key,
                        webhook_version: opened.version,
                    })
                    .await?;
                }
                Door::Github => {
                    update!(routine {
                        encrypted_github_secret: key,
                        github_version: opened.version,
                    })
                    .await?;
                }
            }

            Ok(opened)
        })
        .await?;

    announce(routine.nano_id).await?;

    Ok(opened)
}

/// Forget when an archived nano's routines are due. Call it in the transaction that archives it.
pub async fn set_aside(nano: &Nano) -> laravel::Result<()> {
    update!(Routine::query().filter(Routine::nano_id.eq(nano.id)) {
        next_run_at: None::<Timestamp>,
    })
    .await?;

    for routine in of(nano.id).await? {
        github_deliveries::forget(routine.id).await?;
    }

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

        let before = user.zone();

        update!(user {
            timezone: Some(timezone.to_owned())
        })
        .await?;

        let planned = Routine::query()
            .filter(Routine::user_id.eq(user.id))
            .filter(!Routine::next_run_at.is_null())
            .get()
            .await?;

        for mut routine in planned {
            let mut timers = routine.timers.clone();
            let next = timers.follow(&user.zone(), laravel::now().timestamp());

            // One that doesn't go by the clock stays as it is, also when it's due and waits...
            if timers != routine.timers {
                update!(routine {
                    timers: timers,
                    next_run_at: next,
                })
                .await?;
            }
        }

        backup_schedules::follow(&user, &before).await
    })
    .await?;

    laravel::resolve::<Feed>().await?.person_changed(user);

    Ok(())
}

async fn plan(mut routine: Routine, zone: &TimeZone, now: Timestamp) -> laravel::Result<()> {
    if !routine.active {
        return Ok(());
    }

    let mut timers = routine.timers.clone();
    let next = timers.plan(zone, now);
    let active = routine.stays_on() || !timers.are_over(now);

    update!(routine {
        timers: timers,
        next_run_at: next,
        active: active,
    })
    .await
}

/// Make sure there's room for one more, and clear out the oldest reminders that are over.
async fn make_room(nano_id: u64, now: Timestamp) -> laravel::Result<bool> {
    let (over, current): (Vec<_>, Vec<_>) = of(nano_id).await?.into_iter().partition(|routine| routine.is_over(now));
    let extra = over.len().saturating_sub(MAX_OVER);

    for routine in over.into_iter().take(extra) {
        routine.delete().await?;
    }

    Ok(current.len() < MAX_ROUTINES)
}

pub async fn announce(nano_id: u64) -> laravel::Result<()> {
    db::after_commit(async move || {
        if let Some(nano) = Nano::find(nano_id).await? {
            laravel::resolve::<Feed>().await?.changed(&nano);
        }

        Ok(())
    })
    .await
}
