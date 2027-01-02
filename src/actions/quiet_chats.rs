//! What nanos do by themselves once a chat has gone quiet: they look back at it, to learn from it or to report
//! what they worked on. Nobody asked for that, so it never keeps anyone waiting and only shows if something came
//! of it.

use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use laravel::db;
use laravel::time::{SignedDuration, Timestamp};

use crate::actions::delegation::{self, Aftermath};
use crate::actions::messaging::answers;
use crate::actions::runs::Place;
use crate::actions::{learning, routine_runs, runs, spaces, spending, work_history};
use crate::models::{Nano, Person, Run, RunStatus, Trigger};

/// How long nothing may have happened in a chat before its nano looks back.
const QUIET_FOR: SignedDuration = SignedDuration::from_mins(10);

/// An older chat stays as it is, or a server that was off for a while would have every nano look back at once.
const RECENT: SignedDuration = SignedDuration::from_hours(24);

/// How many of a nano's latest runs to go by.
const LATEST_RUNS: u64 = 30;

/// How many messages are worth a look, with calls and results.
const fn worth_a_look(why: Trigger) -> u64 {
    match why {
        // About two turns, or one task with a step or two. If nothing came of them, the nano says so...
        Trigger::WorkReport => 4,
        // About ten turns, or one task with ten steps...
        _ => 20,
    }
}

/// What it says in the run's place in lists. The nano reads what `told` gives it.
const fn prompt(why: Trigger) -> &'static str {
    match why {
        Trigger::WorkReport => "Reporting what it worked on",
        _ => "Looking back at the chat",
    }
}

/// Have every nano look back whose chat has gone quiet since enough happened there.
pub async fn look_back_due() -> laravel::Result<()> {
    let nanos = Nano::query().filter(Nano::archived_at.is_null()).get().await?;

    for nano in nanos {
        // One that can't is no reason to hold up the others...
        if let Err(error) = look_back_if_due(&nano).await {
            laravel::report(error);
        }
    }

    Ok(())
}

async fn look_back_if_due(nano: &Nano) -> laravel::Result<()> {
    let is_added = db::transaction(async |_tx| {
        // One after the other, so a report is about the work and not about what was learned from it...
        for why in Trigger::LOOKS_BACK {
            if let Some(person) = whose_turn(nano, why).await? {
                add(nano, person, why).await?;

                return Ok(true);
            }
        }

        Ok(false)
    })
    .await?;

    if is_added {
        runs::start(nano).await?;
    }

    Ok(())
}

/// Have a nano look back at what it did for someone, whether or not it's time for that.
pub async fn look_back(nano: &Nano, person: impl Into<Person>, why: Trigger) -> laravel::Result<()> {
    add(nano, person.into(), why).await?;

    runs::start(nano).await
}

async fn add(nano: &Nano, person: Person, why: Trigger) -> laravel::Result<Run> {
    let place = Place {
        may_pass: true,
        ..Place::default()
    };

    runs::add(nano, person, why, prompt(why), place).await
}

/// Whose work in its own chat a nano should look back at now.
async fn whose_turn(nano: &Nano, why: Trigger) -> laravel::Result<Option<Person>> {
    let latest = Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .filter(Run::group_id.is_null())
        .filter(Run::nanos_own())
        .filter(Run::trigger.ne(Trigger::Routine))
        .order_by(Run::id.desc())
        .limit(LATEST_RUNS)
        .get()
        .await?;
    let now = Timestamp::from(laravel::now());
    let work: Vec<_> = latest.iter().filter(|run| !run.trigger.looks_back()).collect();
    let Some(ended) = work.iter().map(|run| run.updated_at).max() else {
        return Ok(None);
    };

    if ended > now - QUIET_FOR || ended < now - RECENT {
        return Ok(None);
    }

    let mut unfinished = runs::unfinished(vec![nano.id]).await?;
    // What guests have it do is beside its chat...
    unfinished.retain(|run| run.guest_id.is_none());

    if unfinished.iter().any(|run| run.status != RunStatus::Waiting) {
        return Ok(None);
    }

    let mut seen: Vec<Person> = Vec::new();

    for run in work {
        let person = Person::from(run);

        if seen.contains(&person) {
            continue;
        }

        seen.push(person);

        // It isn't over while it waits for them...
        if !unfinished.iter().any(|run| Person::from(run) == person) && is_due(nano, person, why).await? {
            return Ok(Some(person));
        }
    }

    Ok(None)
}

async fn is_due(nano: &Nano, person: Person, why: Trigger) -> laravel::Result<bool> {
    let looks = Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .filter(Run::user_id.eq(person.id()))
        .filter(Run::trigger.eq(why))
        .order_by(Run::id.desc());
    let latest = looks.clone().first().await?.map_or(0, |run| run.id);
    // One that was cut off comes again, but only after something new, or a stop would only last a minute...
    let whole = looks
        .filter(Run::status.ne(RunStatus::Stopped))
        .first()
        .await?
        .map_or(0, |run| run.id);

    Ok(messages_since(nano, person, latest).await? > 0
        && messages_since(nano, person, whole).await? >= worth_a_look(why)
        && is_wanted(nano, person, why).await?
        && spaces::role(person, nano.space_id).await?.is_some()
        && spending::hold_on(nano, person).await?.is_none())
}

async fn is_wanted(nano: &Nano, person: Person, why: Trigger) -> laravel::Result<bool> {
    match why {
        Trigger::WorkReport => Ok(work_history::for_nano(nano, person).await?.is_some()),
        _ => learning::is_on(person).await,
    }
}

/// How many messages came of a person's work in a nano's own chat after a run. What routines did there has
/// instructions of its own.
async fn messages_since(nano: &Nano, person: Person, run_id: u64) -> laravel::Result<u64> {
    let (nano_id, user_id, conversation_id) = (nano.id, person.id(), nano.conversation_id.as_str());

    // The `+` lets the index find the messages of each run, as in `Transcript::load`...
    let count = db::query!(
        "SELECT COUNT(*) FROM (
            SELECT id FROM runs WHERE nano_id = {nano_id} AND id > {run_id} AND user_id = {user_id}
            AND group_id IS NULL AND subagent_id IS NULL AND guest_id IS NULL AND trigger NOT IN ('routine', 'learning', 'work_report')
            ORDER BY id DESC LIMIT {LATEST_RUNS}
        ) AS work CROSS JOIN agent_conversation_messages AS messages
        ON messages.conversation_id = {conversation_id} AND json_extract(messages.meta, '$.run_id') = +work.id"
    )
    .scalar::<u64>()
    .await?;

    Ok(count.unwrap_or_default())
}

/// Let a nano's other work go first. What it's looking back at stays there for the next time.
///
/// One that its person has answered goes on, because they said yes to something. Boxed, because ending a run can
/// start others, which does this too.
pub fn make_way(nano: Nano) -> BoxFuture<'static, laravel::Result<()>> {
    async move { step_aside(&nano).await }.boxed()
}

async fn step_aside(nano: &Nano) -> laravel::Result<()> {
    let aftermath = db::transaction(async |_tx| {
        let mut own = runs::unfinished(vec![nano.id]).await?;
        own.retain(Run::is_nanos_own);

        let is_wanted = own
            .iter()
            .any(|run| run.status == RunStatus::Queued && !run.trigger.looks_back());

        if !is_wanted {
            return Ok(Aftermath::default());
        }

        own.retain(|run| run.trigger.looks_back() && run.status != RunStatus::Waiting && run.waiting_since.is_none());

        delegation::end(own).await
    })
    .await?;

    aftermath.carry_out().await
}

/// Leave a look back out of the chat if nothing came of it, however it ended. Call it in the transaction that ends
/// the run.
pub async fn settle_down(run: &Run, nano: &Nano) -> laravel::Result<()> {
    if !run.trigger.looks_back() || has_done_something(run, nano).await? {
        return Ok(());
    }

    routine_runs::hush(run, nano).await
}

async fn has_done_something(run: &Run, nano: &Nano) -> laravel::Result<bool> {
    let results = answers::returned(nano, run.id, 0).await?;

    Ok(results.iter().any(|result| {
        !result.failed
            && !result.denied
            && match run.trigger {
                Trigger::WorkReport => result.name == "report_work",
                _ => learning::has_kept(&result.name, &result.output),
            }
    }))
}
