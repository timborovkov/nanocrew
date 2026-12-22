use laravel::db;
use laravel::model::{create, update};
use laravel::time::Timestamp;
use laravel::time::tz::TimeZone;

use crate::actions::webhooks;
use crate::models::{BadSchedule, Nano, Routine, User, When};
use crate::services::feed::Feed;

/// How many routines one nano can have. Reminders that are over don't count.
pub const MAX_ROUTINES: usize = 25;

/// How many of those are kept to look back at.
const MAX_OVER: usize = 10;

/// What to change about a routine. `None` leaves a part alone.
#[derive(Default)]
pub struct Change {
    pub name: Option<String>,
    pub instruction: Option<String>,
    pub when: Option<When>,
    pub active: Option<bool>,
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
pub async fn zone(user_id: u64) -> laravel::Result<TimeZone> {
    Ok(User::find_or_fail(user_id).await?.zone())
}

pub async fn add(nano: &Nano, name: &str, instruction: &str, when: &When) -> laravel::Result<Saved> {
    let now = laravel::now().timestamp();

    let saved = db::transaction(async |_tx| {
        let zone = zone(nano.user_id).await?;
        let schedule = match when.read(&zone, now) {
            Ok(schedule) => schedule,
            Err(refused) => return Ok(Saved::Refused(refused)),
        };
        let archived = Nano::find_or_fail(nano.id).await?.archived_at.is_some();

        if !make_room(nano.id, now).await? {
            return Ok(Saved::Full);
        }

        let routine = create!(Routine {
            user_id: nano.user_id,
            nano_id: nano.id,
            name: name.trim(),
            instruction: instruction.trim(),
            next_run_at: schedule.next(None, &zone, now).filter(|_| !archived),
            schedule: schedule,
            active: true,
        })
        .await?;

        Ok(Saved::Done(Box::new(routine)))
    })
    .await?;

    announce(nano.user_id, nano.id).await?;

    Ok(saved)
}

pub async fn change(routine: &Routine, change: &Change) -> laravel::Result<Saved> {
    let now = laravel::now().timestamp();

    let saved = db::transaction(async |_tx| {
        let mut routine = Routine::find_or_fail(routine.id).await?;
        let zone = zone(routine.user_id).await?;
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

        if resumed && routine.webhook_id.is_none() && schedule.is_over(now) {
            return Ok(Saved::Refused(BadSchedule {
                field: "at",
                message: "That time has passed. Choose a new one.",
            }));
        }

        // Saving anything else doesn't disturb when it's due...
        let next = if !active || archived {
            None
        } else if resumed || rescheduled {
            schedule.next(None, &zone, now)
        } else {
            routine.next_run_at
        };
        let (name, instruction) = (routine.name.clone(), routine.instruction.clone());
        let failures = if resumed { 0 } else { routine.failures };

        update!(routine {
            name: change.name.as_deref().map_or(name, |name| name.trim().to_owned()),
            instruction: change
                .instruction
                .as_deref()
                .map_or(instruction, |text| text.trim().to_owned()),
            schedule: schedule,
            active: active,
            next_run_at: next,
            failures: failures,
        })
        .await?;

        Ok(Saved::Done(Box::new(routine)))
    })
    .await?;

    announce(routine.user_id, routine.nano_id).await?;

    Ok(saved)
}

/// Delete a routine. A run it already started carries on, unless it's stopped first.
pub async fn remove(routine: Routine) -> laravel::Result<()> {
    let (user_id, nano_id) = (routine.user_id, routine.nano_id);

    routine.delete().await?;
    announce(user_id, nano_id).await
}

/// Give a routine a webhook, or give the one it has a new key. The key is never shown again.
pub async fn open_webhook(routine: &Routine) -> laravel::Result<webhooks::Opened> {
    let opened = webhooks::Opened::new(routine.webhook_id.clone());

    set_webhook(routine, Some(opened.id.clone()), Some(opened.encrypted_key()?)).await?;

    Ok(opened)
}

pub async fn close_webhook(routine: &Routine) -> laravel::Result<()> {
    set_webhook(routine, None, None).await
}

async fn set_webhook(routine: &Routine, id: Option<String>, key: Option<String>) -> laravel::Result<()> {
    update!(Routine::query().filter(Routine::id.eq(routine.id)) {
        webhook_id: id,
        encrypted_webhook_key: key,
    })
    .await?;

    announce(routine.user_id, routine.nano_id).await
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
    let zone = zone(nano.user_id).await?;

    for routine in of(nano.id).await? {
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

    laravel::resolve::<Feed>().await?.shared_changed(user.id);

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

pub async fn announce(user_id: u64, nano_id: u64) -> laravel::Result<()> {
    laravel::resolve::<Feed>().await?.changed(user_id, nano_id);

    Ok(())
}
