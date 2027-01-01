use laravel::ai::{self, ToolContext};
use laravel::time::tz::TimeZone;
use serde_json::{Value, json};

use super::super::NanoAgent;
use crate::actions::managing::{self, Other};
use crate::actions::routines::{self, Author, Change, MAX_ROUTINES, Saved, Starts};
use crate::actions::{approvals, delegation};
use crate::models::{GithubEvent, Nano, OnBehalf, Person, Routine, Whens};

/// Set up a routine: something you do by yourself later, once or again and again. Use it for
/// requests like "every weekday at 8, summarise the news", "remind me in 20 minutes" and "look at each
/// new issue on GitHub". To be told once, like "tell me when the deploy is done", set `wait_until` too.
#[ai::tool(sequential)]
#[expect(clippy::too_many_arguments, reason = "the model fills in each one")]
pub async fn create_routine(
    agent: &NanoAgent,
    call: ToolContext,
    /// A few words your owner will recognise.
    #[validate(min_length = 1, max_length = 80)]
    name: String,
    /// What to do each time, with everything you need to know then. If your owner only wants to hear when
    /// there's something new, say so here. Then a run that finds nothing disturbs nobody.
    #[validate(min_length = 1, max_length = 10_000)]
    instruction: String,
    /// When it runs, in your owner's timezone: up to 5 schedules, or an empty list for only when your
    /// owner starts it.
    when: Whens,
    /// Words or phrases, if events should only start it when they hold one of these. Upper and lower
    /// case are the same.
    only_when: Option<Vec<String>>,
    /// True lets another app start it with a webhook.
    webhook: Option<bool>,
    /// What has to happen on GitHub to start it, if anything.
    github: Option<Vec<GithubEvent>>,
    /// A command that runs on your computer before each run, to see whether there's anything to do. Use one
    /// whenever a command can tell, because a run that finds nothing then costs nothing. Let it print what's new,
    /// and print nothing and end with exit code 0 or 1 if there is nothing. Any other exit code counts as broken, and
    /// so does taking longer than a minute. It has to remember by itself what it has seen, such as in a file. Try it
    /// with run_command first.
    #[validate(max_length = 10_000)]
    check: Option<String>,
    /// Only for something that happens once: the date and time in your owner's timezone, like 2030-01-31T09:00,
    /// until when to wait for it. It needs a schedule or an event to look with. It ends by itself once it has
    /// happened, and after this time you tell your owner that it hasn't.
    wait_until: Option<String>,
    /// The other nano that does it, if it isn't you. Only for nanos that manage others.
    for_nano: Option<Other>,
) -> laravel::Result<Value> {
    let approved = agent.check(&call, "create_routine", json!({})).await?;
    let nano = whose(agent, for_nano.as_ref()).await?;

    let (name, instruction) = (written(&name)?, written(&instruction)?);

    outcome(
        agent,
        routines::add(
            &nano,
            agent.gate.person(),
            name,
            instruction,
            Starts {
                when,
                only_when: only_when.unwrap_or_default(),
                webhook: webhook.unwrap_or_default(),
                github: github.unwrap_or_default(),
                check,
                wait_until,
            },
            author(agent, approved, for_nano.is_some()).await?,
        )
        .await?,
    )
    .await
}

/// See your routines, or another nano's, and the date and time where your owner is.
#[ai::tool]
pub async fn list_routines(
    agent: &NanoAgent,
    call: ToolContext,
    /// The other nano whose routines you want, if not your own. Only for nanos that manage others.
    for_nano: Option<Other>,
) -> laravel::Result<Value> {
    agent.check(&call, "list_routines", json!({})).await?;

    let zone = routines::zone(agent.gate.person()).await?;
    let all = routines::of(whose(agent, for_nano.as_ref()).await?.id).await?;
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
    /// All its schedules from now on, in your owner's timezone, also those that stay.
    when: Option<Whens>,
    /// False pauses it, and true starts it again.
    active: Option<bool>,
    /// Words or phrases an event has to hold one of to start it, all of them from now on. An empty list
    /// lets every event start it.
    only_when: Option<Vec<String>>,
    /// True lets another app start it with a webhook. False takes that away, and its address and key
    /// stop working for good.
    webhook: Option<bool>,
    /// Everything on GitHub that starts it from now on. An empty list turns that off, and its address
    /// and secret stop working for good.
    github: Option<Vec<GithubEvent>>,
    /// Another command that looks first whether there's anything to do, as in create_routine. An empty text takes
    /// it away.
    #[validate(max_length = 10_000)]
    check: Option<String>,
    /// Another date and time until when to wait for something that happens once. An empty text makes it a routine
    /// that goes on for good.
    wait_until: Option<String>,
    /// The other nano that has it, if it isn't yours.
    for_nano: Option<Other>,
) -> laravel::Result<Value> {
    let approved = agent.check(&call, "change_routine", json!({})).await?;

    let routine = find(agent, for_nano.as_ref(), id, &current_name).await?;

    for text in name.iter().chain(&instruction) {
        written(text)?;
    }

    let change = Change {
        name,
        instruction,
        when,
        only_when,
        webhook,
        github,
        check,
        wait_until,
        active,
        to_telegram: None,
    };

    outcome(
        agent,
        routines::change(
            &routine,
            agent.gate.person(),
            &change,
            author(agent, approved, for_nano.is_some()).await?,
        )
        .await?,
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
    /// The other nano that has it, if it isn't yours.
    for_nano: Option<Other>,
) -> laravel::Result<String> {
    agent.check(&call, "delete_routine", json!({})).await?;

    let routine = find(agent, for_nano.as_ref(), id, &name).await?;
    let done = format!("Deleted: {}", routine.name);

    routines::remove(routine).await?;

    Ok(done)
}

/// The nano that a call is about: this one, or one it manages.
async fn whose(agent: &NanoAgent, other: Option<&Other>) -> laravel::Result<Nano> {
    match other {
        Some(other) => managing::other(&agent.nano, agent.gate.person(), other).await,
        None => Ok(agent.nano.clone()),
    }
}

/// A routine of that nano, for the person this one works for now. Any other looks like it isn't there.
///
/// The owner may have said yes to the name they saw, so that has to be right too.
async fn find(agent: &NanoAgent, other: Option<&Other>, id: u64, name: &str) -> laravel::Result<Routine> {
    let nano = whose(agent, other).await?;

    Routine::find(id)
        .await?
        .filter(|routine| routine.nano_id == nano.id && routine.name == name.trim())
        .filter(|routine| Person::from(routine) == agent.gate.person())
        .ok_or_else(|| {
            laravel::abort_with(
                404,
                "There's no routine with that id and name. Look with list_routines.",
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
///
/// One for another nano is for this one, as if it had asked that one to set it up. So it's held to the same rules.
async fn author(agent: &NanoAgent, approved: bool, for_other: bool) -> laravel::Result<Author> {
    let on_behalf = match &agent.team {
        Some(team) => {
            let by_mail = approvals::came_unproven(&team.run).await?;

            match delegation::on_behalf(&team.run).await? {
                Some(on_behalf) => Some(OnBehalf {
                    by_mail: by_mail || on_behalf.by_mail,
                    ..on_behalf
                }),
                // Later nobody looks at the mail any more, so this nano is held to it too. Its owner's yes to
                // one card doesn't end that, like when another nano asked...
                None if by_mail => Some(OnBehalf {
                    nano_id: Some(agent.nano.id),
                    name: agent.nano.name.clone(),
                    mode: agent.gate.mode(),
                    by_mail,
                }),
                None => None,
            }
        }
        None => None,
    };
    let on_behalf = on_behalf.or_else(|| {
        for_other.then(|| OnBehalf {
            nano_id: Some(agent.nano.id),
            name: agent.nano.name.clone(),
            mode: agent.gate.mode(),
            by_mail: false,
        })
    });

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
            format!("There are {MAX_ROUTINES} routines already, which is the most for one nano. Nothing was saved."),
        )),
        Saved::Refused(refused) => Err(laravel::abort_with(
            422,
            format!("Nothing was saved. {} ({})", refused.message, refused.field),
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
        "when": routine.timers.written(&zone),
        "only_when": routine.only_when,
        "webhook": door(routine.webhook_id.is_some(), routine.encrypted_webhook_key.is_some()),
        "github": routine.github_events,
        "github_address": door(routine.github_id.is_some(), routine.encrypted_github_secret.is_some()),
        "check": routine.check_command,
        "next_run": routine
            .next_run_at
            .map(|next| next.to_zoned_datetime(zone.clone()).strftime("%A %Y-%m-%dT%H:%M, %Q").to_string()),
    });

    if let Some(until) = routines::written_wait(routine, &zone) {
        described["waits_until"] = json!(until);

        if routine.wait_over {
            described["waiting"] = json!("over");
        }
    }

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

/// What a nano gets to know about an address that starts its routine. It never sees the address or the
/// key, because whoever has those can start it.
fn door(is_open: bool, has_key: bool) -> &'static str {
    match (is_open, has_key) {
        (false, _) => "off",
        (true, true) => "on",
        (true, false) => {
            "not ready: your owner still has to open this routine under Routines, make its key there, and paste \
             that and the address in the other app"
        }
    }
}
