use laravel::ai::{self, ToolContext};
use serde_json::{Value, json};

use super::super::NanoAgent;
use super::super::skills::note;
use crate::actions::skills::{self, Author, Contents, Refusal, Saved, before, read_name};
use crate::models::Skill;

/// Load a skill from your <skills> list: its steps, and any files it comes with. The files are put in
/// the folder it answers with, which is only for this skill. Go there to run one with run_command: by its
/// path, as in `./run.sh`, if it starts with `#!`. Don't keep files of your own there, because a new
/// version empties it.
#[ai::tool(sequential)]
pub async fn use_skill(
    agent: &NanoAgent,
    call: ToolContext,
    /// The skill's name.
    #[validate(min_length = 1, max_length = 64)]
    name: String,
) -> laravel::Result<Value> {
    agent.check(&call, "use_skill", json!({})).await?;

    let skill = find(agent, &name).await?;

    // It brings in whatever it was made from, however clean the chat was until now...
    if skill.unchecked {
        agent.gate.saw_outside().await?;
    }

    let ready = agent.used(skills::unpack(&agent.nano, &skill).await)?;
    agent.shown.add_skill(before(&skill, &ready.contents));

    Ok(json!({
        "note": note(&skill),
        "name": skill.name,
        "description": skill.description,
        "steps": skill.steps,
        "folder": ready.folder,
        "files": ready.contents.files.iter().map(|file| &file.path).collect::<Vec<_>>(),
    }))
}

/// Save a way of working as a new skill, so you can do it the same way next time. Use it when your
/// owner asks for that, and when you worked out how to do something that took several steps or tries and
/// may come up again. Name it for the kind of task. If a skill you have covers it, change that one instead.
#[ai::tool(sequential)]
pub async fn save_skill(
    agent: &NanoAgent,
    call: ToolContext,
    /// A short name in small letters, numbers and dashes, such as weekly-report.
    #[validate(min_length = 1, max_length = 64)]
    name: String,
    /// When to use it, in a sentence or two. This is all you see until you load it.
    #[validate(min_length = 1, max_length = 1_024)]
    description: String,
    /// The steps, in Markdown, with everything someone needs who wasn't here. No passwords or keys.
    #[validate(min_length = 1, max_length = 50_000)]
    steps: String,
    /// True to share it with all of your owner's nanos. Leave out to keep it to yourself.
    shared: Option<bool>,
) -> laravel::Result<String> {
    let approved = agent.check(&call, "save_skill", json!({})).await?;

    // Its owner sees the name as it's written here, so it can't turn into another one...
    if read_name(&name).as_deref() != Some(name.as_str()) {
        return Err(laravel::abort_with(
            422,
            "Use small letters, numbers and dashes for the name, such as weekly-report.",
        ));
    }

    let contents = Contents::read(&name, &description, &steps, Vec::new()).map_err(explain)?;
    agent.keeps_to_itself(shared.unwrap_or(false))?;
    let own = [agent.nano.id];
    let nanos = (!shared.unwrap_or(false)).then_some(own.as_slice());
    let saved = skills::add(agent.gate.person(), &contents, author(agent, approved), nanos, None).await?;

    outcome(agent, saved, "Saved").await
}

/// Change a skill you loaded with use_skill. Leave out what stays the same.
#[ai::tool(sequential)]
pub async fn change_skill(
    agent: &NanoAgent,
    call: ToolContext,
    /// The skill's name.
    #[validate(min_length = 1, max_length = 64)]
    name: String,
    /// When to use it, if that changes.
    #[validate(max_length = 1_024)]
    description: Option<String>,
    /// All of the steps as they should be, if they change.
    #[validate(max_length = 50_000)]
    steps: Option<String>,
) -> laravel::Result<String> {
    let approved = agent.check(&call, "change_skill", json!({})).await?;

    let skill = find(agent, &name).await?;
    let seen = agent
        .shown
        .skill(&skill.name)
        .ok_or_else(|| laravel::abort_with(409, "Load that skill with use_skill first."))?;

    if skill.repository.is_some() {
        return Err(laravel::abort_with(
            422,
            "This skill comes from GitHub, so only your owner can change it. You can save another one instead.",
        ));
    }

    let files = Contents::of(&skill).await?.files;
    let contents = Contents::read(
        &skill.name,
        description.as_deref().unwrap_or(&seen.description),
        steps.as_deref().unwrap_or(&seen.steps),
        files,
    )
    .map_err(explain)?;
    let saved = skills::change(&skill, &seen.fingerprint, &contents, author(agent, approved), None).await?;

    outcome(agent, saved, "Changed").await
}

async fn find(agent: &NanoAgent, name: &str) -> laravel::Result<Skill> {
    skills::find(&agent.nano, agent.gate.person(), name)
        .await?
        .ok_or_else(|| laravel::abort_with(404, "You have no skill with that name. Look at your <skills> list."))
}

/// On Auto the checking model may have passed it, but only the owner's own yes makes it clean. Later
/// runs do what it says.
fn author(agent: &NanoAgent, approved: bool) -> Author {
    Author::Nano {
        id: agent.nano.id,
        unchecked: agent.gate.has_outside() && !approved,
    }
}

fn explain(refusal: Refusal) -> laravel::Error {
    laravel::abort_with(422, format!("Nothing was saved. {}", refusal.message))
}

async fn outcome(agent: &NanoAgent, saved: Saved, done: &str) -> laravel::Result<String> {
    match saved {
        Saved::Done(skill) => {
            let contents = Contents::of(&skill).await?;
            agent.shown.add_skill(before(&skill, &contents));

            Ok(format!("{done}: {}", skill.name))
        }
        Saved::Taken => Err(laravel::abort_with(
            409,
            "There’s a skill with that name already. Pick another name, or change that one.",
        )),
        Saved::Full => Err(laravel::abort_with(
            422,
            "Your owner has 100 skills, which is the most. Nothing was saved.",
        )),
        Saved::Stale => Err(laravel::abort_with(
            409,
            "That skill has changed since you loaded it. Load it again with use_skill.",
        )),
    }
}
