use laravel::ai::{self, ToolContext};
use laravel::time::tz::TimeZone;
use serde_json::{Value, json};

use super::super::NanoAgent;
use crate::actions::delegation;
use crate::actions::routines::{self, Author, Change, MAX_ROUTINES, Saved};
use crate::models::{OnBehalf, Person, Routine, When};

/// Set up a routine: something you do by yourself later, once or again and again. Use it for
/// requests like "every weekday at 8, summarise the news" and "remind me in 20 minutes".
#[ai::tool(sequential)]
pub async fn create_routine(
    agent: &NanoAgent,
    call: ToolContext,
    /// A few words your owner will recognise.
    #[validate(min_length = 1, max_length = 80)]
    name: String,
    /// What to do each time, with everything you need to know then.
    #[validate(min_length = 1, max_length = 10_000)]
    instruction: String,
    /// When it runs, in your owner's timezone.
    when: When,
) -> laravel::Result<Value> {
    let approved = agent.check(&call, "create_routine", json!({})).await?;

    let (name, instruction) = (written(&name)?, written(&instruction)?);

    outcome(
        agent,
        routines::add(
            &agent.nano,
            agent.gate.person(),
            name,
            instruction,
            &when,
            author(agent, approved).await?,
        )
        .await?,
    )
    .await
}

/// See your routines, and the date and time where your owner is.
#[ai::tool]
pub async fn list_routines(agent: &NanoAgent, call: ToolContext) -> laravel::Result<Value> {
    agent.check(&call, "list_routines", json!({})).await?;

    let zone = routines::zone(agent.gate.person()).await?;
    let all = routines::of(agent.nano.id).await?;
    show(agent, &all).await?;

    let mut described = Vec::with_capacity(all.len());

    for routine in &all {
        described.push(describe(agent, routine).await?);
    }

    Ok(json!({
        "now": laravel::now().timestamp().to_zoned_datetime(zone.clone()).strftime("%A %Y-%m-%dT%H:%M, %Q").to_string(),
        "routines": described,
    }))
}

/// Change one of your routines, or pause it. Leave out what stays the same. Someone else's you can't
/// change. Your owner can take it over in the app.
#[ai::tool(sequential)]
#[expect(clippy::too_many_arguments, reason = "the model fills in each one")]
pub async fn change_routine(
    agent: &NanoAgent,
    call: ToolContext,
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
    let approved = agent.check(&call, "change_routine", json!({})).await?;

    let routine = find(agent, id, &current_name).await?;

    for text in name.iter().chain(&instruction) {
        written(text)?;
    }

    let change = Change {
        name,
        instruction,
        when,
        active,
        to_telegram: None,
    };

    outcome(
        agent,
        routines::change(&routine, agent.gate.person(), &change, author(agent, approved).await?).await?,
    )
    .await
}

/// Delete one of your routines, unless it's someone else's.
#[ai::tool(sequential)]
pub async fn delete_routine(
    agent: &NanoAgent,
    call: ToolContext,
    /// The routine's id, from list_routines.
    id: u64,
    /// Its name, so your owner can tell which one you mean.
    name: String,
) -> laravel::Result<String> {
    agent.check(&call, "delete_routine", json!({})).await?;

    let routine = find(agent, id, &name).await?;
    let done = format!("Deleted: {}", routine.name);

    routines::remove(routine).await?;

    Ok(done)
}

/// A routine of this nano, for the person it works for now. Any other looks like it isn't there.
///
/// The owner may have said yes to the name they saw, so that has to be right too.
async fn find(agent: &NanoAgent, id: u64, name: &str) -> laravel::Result<Routine> {
    Routine::find(id)
        .await?
        .filter(|routine| routine.nano_id == agent.nano.id && routine.name == name.trim())
        .filter(|routine| Person::from(routine) == agent.gate.person())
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

/// On Auto the checking model may have passed it, but only the owner's own yes makes it clean. Its runs
/// may act on what it says without asking them.
///
/// Those runs come later, when nobody can tell any more who asked, so that's saved with it.
async fn author(agent: &NanoAgent, approved: bool) -> laravel::Result<Author> {
    let on_behalf = match &agent.team {
        Some(team) => delegation::on_behalf(&team.run).await?,
        None => None,
    };

    Ok(Author::Nano {
        in_routine: agent.in_routine,
        after_outside: agent.gate.has_outside(),
        approved,
        on_behalf: on_behalf.map(|on_behalf| OnBehalf {
            mode: agent.gate.mode(),
            ..on_behalf
        }),
    })
}

/// A routine that nobody checked brings in whatever it was made from, however clean the chat was. So
/// does someone else's.
async fn show(agent: &NanoAgent, routines: &[Routine]) -> laravel::Result<()> {
    let person = agent.gate.person();

    if routines
        .iter()
        .any(|routine| routine.is_marked() || Person::from(routine) != person)
    {
        agent.gate.saw_outside().await?;
    }

    Ok(())
}

async fn outcome(agent: &NanoAgent, saved: Saved) -> laravel::Result<Value> {
    match saved {
        Saved::Done(routine) => {
            show(agent, std::slice::from_ref(&*routine)).await?;

            describe(agent, &routine).await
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

async fn describe(agent: &NanoAgent, routine: &Routine) -> laravel::Result<Value> {
    // Its times are in the timezone of whoever it's for...
    let zone: TimeZone = routines::zone(routine).await?;
    let mut described = json!({
        "id": routine.id,
        "name": routine.name,
        "instruction": routine.instruction,
        "active": routine.active,
        "when": routine.schedule.written(&zone),
        "next_run": routine
            .next_run_at
            .map(|next| next.to_zoned_datetime(zone.clone()).strftime("%A %Y-%m-%dT%H:%M, %Q").to_string()),
    });

    if Person::from(routine) != agent.gate.person() {
        described["for"] = json!(format!(
            "Someone else, not your owner. Its times are in {}.",
            timezone(&zone)
        ));
    }

    Ok(described)
}

fn timezone(zone: &TimeZone) -> &str {
    zone.iana_name().unwrap_or("UTC")
}
