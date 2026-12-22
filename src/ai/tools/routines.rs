use laravel::ai;
use laravel::time::tz::TimeZone;
use serde_json::{Value, json};

use super::super::NanoAgent;
use crate::actions::history;
use crate::actions::routines::{self, Author, Change, MAX_ROUTINES, Origin, Saved};
use crate::models::{Nano, Routine, Run, When};

/// Set up a routine: something you do by yourself later, once or again and again. Use it for
/// requests like "every weekday at 8, summarise the news" and "remind me in 20 minutes".
#[ai::tool(sequential)]
pub async fn create_routine(
    agent: &NanoAgent,
    /// A few words your owner will recognise.
    #[validate(min_length = 1, max_length = 80)]
    name: String,
    /// What to do each time, with everything you need to know then.
    #[validate(min_length = 1, max_length = 10_000)]
    instruction: String,
    /// When it runs, in your owner's timezone.
    when: When,
) -> laravel::Result<Value> {
    let (name, instruction) = (written(&name)?, written(&instruction)?);

    outcome(
        agent,
        routines::add(&agent.nano, name, instruction, &when, author(agent).await?).await?,
    )
    .await
}

/// See your routines, and the date and time where your owner is.
#[ai::tool]
pub async fn list_routines(agent: &NanoAgent) -> laravel::Result<Value> {
    let zone = routines::zone(agent.nano.user_id).await?;
    let all = routines::of(agent.nano.id).await?;
    note(agent, &all).await?;

    Ok(json!({
        "now": laravel::now().timestamp().to_zoned_datetime(zone.clone()).strftime("%A %Y-%m-%dT%H:%M, %Q").to_string(),
        "routines": all.iter().map(|routine| describe(routine, &zone)).collect::<Vec<_>>(),
    }))
}

/// Change one of your routines, or pause it. Leave out what stays the same.
#[ai::tool(sequential)]
pub async fn change_routine(
    agent: &NanoAgent,
    /// The routine's id, from list_routines.
    id: u64,
    /// The name it has now, so your owner can tell which one you mean.
    current_name: String,
    /// A new name.
    #[validate(max_length = 80)]
    name: Option<String>,
    #[validate(max_length = 10_000)] instruction: Option<String>,
    /// The whole new schedule, in your owner's timezone.
    when: Option<When>,
    /// False pauses it, and true starts it again.
    active: Option<bool>,
) -> laravel::Result<Value> {
    let routine = find(&agent.nano, id, &current_name).await?;

    for text in name.iter().chain(&instruction) {
        written(text)?;
    }

    let change = Change {
        name,
        instruction,
        when,
        active,
    };

    outcome(agent, routines::change(&routine, &change, author(agent).await?).await?).await
}

/// Delete one of your routines.
#[ai::tool(sequential)]
pub async fn delete_routine(
    agent: &NanoAgent,
    /// The routine's id, from list_routines.
    id: u64,
    /// Its name, so your owner can tell which one you mean.
    name: String,
) -> laravel::Result<String> {
    let routine = find(&agent.nano, id, &name).await?;
    let done = format!("Deleted: {}", routine.name);

    routines::remove(routine).await?;

    Ok(done)
}

/// A routine of this nano. Another nano's looks like it isn't there.
///
/// The owner may have said yes to the name they saw, so that has to be right too.
async fn find(nano: &Nano, id: u64, name: &str) -> laravel::Result<Routine> {
    Routine::find(id)
        .await?
        .filter(|routine| routine.nano_id == nano.id && routine.name == name.trim())
        .ok_or_else(|| {
            laravel::abort_with(
                404,
                "You have no routine with that id and name. Look with list_routines.",
            )
        })
}

fn written(text: &str) -> laravel::Result<&str> {
    let text = text.trim();

    if text.is_empty() {
        return Err(laravel::abort_with(422, "The name and instruction can't be empty."));
    }

    Ok(text)
}

/// Who a nano's routine is by. Looked up each time, because of what it may have read since.
async fn author(agent: &NanoAgent) -> laravel::Result<Author> {
    let origin = match agent.run_id {
        Some(run_id) => history::origin(&agent.nano, &Run::find_or_fail(run_id).await?).await?,
        None => Origin::default(),
    };

    Ok(Author::Nano(origin))
}

/// Remember what this run gets to read, in case it copies it.
async fn note(agent: &NanoAgent, shown: &[Routine]) -> laravel::Result<()> {
    if let Some(run_id) = agent.run_id
        && shown.iter().any(|routine| routine.written_after_outside)
    {
        Run::query()
            .filter(Run::id.eq(run_id))
            .update()
            .read_outside(true)
            .await?;
    }

    Ok(())
}

async fn outcome(agent: &NanoAgent, saved: Saved) -> laravel::Result<Value> {
    match saved {
        Saved::Done(routine) => {
            note(agent, std::slice::from_ref(&*routine)).await?;

            Ok(describe(&routine, &routines::zone(routine.user_id).await?))
        }
        Saved::Full => Err(laravel::abort_with(
            422,
            format!("You have {MAX_ROUTINES} routines, which is the most. Nothing was saved."),
        )),
        Saved::Refused(refused) => Err(laravel::abort_with(
            422,
            format!("Nothing was saved. {} (when.{})", refused.message, refused.field),
        )),
    }
}

fn describe(routine: &Routine, zone: &TimeZone) -> Value {
    json!({
        "id": routine.id,
        "name": routine.name,
        "instruction": routine.instruction,
        "active": routine.active,
        "when": routine.schedule.written(zone),
        "next_run": routine
            .next_run_at
            .map(|next| next.to_zoned_datetime(zone.clone()).strftime("%A %Y-%m-%dT%H:%M, %Q").to_string()),
    })
}
