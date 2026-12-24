use std::collections::{HashMap, HashSet};

use laravel::db;
use laravel::task;
use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio::sync::{Mutex, Semaphore};

use crate::actions::nanos::Profile;
use crate::actions::routines::{self, Starts};
use crate::actions::skills::{self, Contents};
use crate::actions::{groups, memories, nanos, spaces};
use crate::models::{Color, Group, Nano, User};
use crate::services::feed::Feed;
use crate::services::imports::{self, File, Found, NewBot, NewGroup, NewRoutine, NewSkill, free_name};

/// How many characters a routine's instruction can have, with the skills it uses.
const MAX_INSTRUCTION: usize = 10_000;

/// Reading one can take a lot of memory.
static READING: Semaphore = Semaphore::const_new(1);

/// Two that make the same nanos at once would make them twice.
static MAKING: Mutex<()> = Mutex::const_new(());

/// What an import comes to, before anything is made of it.
#[derive(Serialize)]
pub struct Preview {
    #[serde(flatten)]
    found: Found,
    /// The bots that seem to be in the space already, by their ID here.
    already: Vec<String>,
    /// Stands for what's on the page.
    seen: String,
    /// The same for every try to make all this, so none of it is made twice.
    key: String,
}

/// How it went.
#[derive(Serialize)]
pub struct Outcome {
    nanos: Vec<Made>,
    groups: Vec<Made>,
}

#[derive(Serialize)]
pub struct Made {
    /// Its ID in the import.
    key: String,
    name: String,
    /// The nano or group it is now.
    id: Option<u64>,
    /// Why it isn't there.
    problem: Option<String>,
    /// What its owner still has to do.
    to_do: Vec<String>,
}

/// Read what someone sent. Nothing is saved.
pub async fn read(user: &User, files: Vec<File>) -> laravel::Result<Result<Found, &'static str>> {
    let room = READING.acquire().await?;
    let (zone, now) = (user.zone(), laravel::now().timestamp());

    // Nothing stops this once it has started, so it keeps its place even if whoever asked is gone...
    Ok(task::spawn_blocking(move || {
        let _room = room;

        imports::read(&files, &zone, now)
    })
    .await?)
}

pub async fn preview(space_id: u64, found: Found) -> laravel::Result<Preview> {
    let there = Nano::query().filter(Nano::space_id.eq(space_id)).get().await?;
    let already = found
        .bots
        .iter()
        .filter(|bot| there.iter().any(|nano| nano.name == bot.name && nano.job == bot.job))
        .map(|bot| bot.id.clone())
        .collect();

    Ok(Preview {
        seen: found.fingerprint(),
        key: laravel::str::uuid7().to_string(),
        already,
        found,
    })
}

/// Make nanos of what someone chose, by the IDs in `chosen`. One that fails doesn't stop the others.
///
/// Every routine is paused, and nothing is connected. With the same `key`, whatever is there already stays
/// as it is.
pub async fn make(
    user: &User,
    space_id: u64,
    found: Found,
    chosen: HashSet<String>,
    key: String,
) -> laravel::Result<Outcome> {
    let user = user.clone();

    // It goes on if whoever asked closes the page...
    task::spawn(async move {
        let _one_at_a_time = MAKING.lock().await;

        make_all(&user, space_id, &found, &chosen, &key).await
    })
    .await?
}

async fn make_all(
    user: &User,
    space_id: u64,
    found: &Found,
    chosen: &HashSet<String>,
    key: &str,
) -> laravel::Result<Outcome> {
    let feed = laravel::resolve::<Feed>().await?;
    let mut made = Vec::new();
    let mut ids = HashMap::new();

    for (index, bot) in found.bots.iter().enumerate() {
        if !chosen.contains(&bot.id) {
            continue;
        }

        let conversation_id = conversation_id(user, space_id, key, &bot.id);
        let (id, problem, to_do) = match make_one(user, space_id, bot, index, chosen, &conversation_id).await {
            Ok((nano, to_do)) => {
                feed.changed(&nano);
                ids.insert(bot.id.as_str(), nano.id);

                (Some(nano.id), None, to_do)
            }
            Err(error) => {
                laravel::report(error);

                let problem = "Something went wrong on the server, so nothing of it was made. Try again.";
                (None, Some(problem.to_owned()), Vec::new())
            }
        };

        made.push(Made {
            key: bot.id.clone(),
            name: bot.name.clone(),
            id,
            problem,
            to_do,
        });
    }

    let mut made_groups = Vec::new();

    for group in found.groups.iter().filter(|group| chosen.contains(&group.id)) {
        let (id, problem) = match make_group(user, space_id, group, &ids).await {
            Ok(Ok(id)) => (Some(id), None),
            Ok(Err(refusal)) => (None, Some(refusal)),
            Err(error) => {
                laravel::report(error);

                (None, Some("Something went wrong on the server. Try again.".to_owned()))
            }
        };

        made_groups.push(Made {
            key: group.id.clone(),
            name: group.name.clone(),
            id,
            problem,
            to_do: Vec::new(),
        });
    }

    feed.space_changed(space_id);

    Ok(Outcome {
        nanos: made,
        groups: made_groups,
    })
}

/// One nano with everything it brings, or nothing of it. Returns what its owner still has to do.
async fn make_one(
    user: &User,
    space_id: u64,
    bot: &NewBot,
    index: usize,
    chosen: &HashSet<String>,
    conversation_id: &str,
) -> laravel::Result<(Nano, Vec<String>)> {
    db::transaction(async |_tx| {
        laravel::abort_unless(spaces::role(user, space_id).await?.is_some(), 404)?;

        let mut to_do = bot.to_do.clone();
        let made_before = Nano::query()
            .filter(Nano::conversation_id.eq(conversation_id))
            .first()
            .await?;

        // The answer to an earlier try got lost...
        if let Some(nano) = made_before {
            to_do.extend(routines_to_do(bot, chosen));

            return Ok((nano, to_do));
        }

        let look = look(index);
        let profile = Profile {
            name: bot.name.clone(),
            role: bot.role.clone(),
            job: bot.job.clone(),
            color: look.0,
            glyph: look.1,
        };
        let nano = nanos::hire_into(user, space_id, profile, conversation_id).await?;
        let texts: Vec<&str> = bot
            .memories
            .iter()
            .filter(|memory| chosen.contains(&memory.id))
            .map(|memory| memory.text.as_str())
            .collect();
        let without_room = memories::bring(&nano, user, &texts).await?;

        if without_room > 0 {
            to_do.push(format!(
                "Its memory is full, so {without_room} of {} didn’t fit. Put them in its instructions or a file if \
                 it needs them.",
                texts.len()
            ));
        }

        let mut names = HashMap::new();

        for skill in bot.skills.iter().filter(|skill| chosen.contains(&skill.id)) {
            match bring_skill(user, &nano, skill).await? {
                Ok(name) => {
                    names.insert(skill.name.as_str(), name);
                }
                Err(reason) => to_do.push(format!("The skill “{}” didn’t come over. {reason}", skill.name)),
            }
        }

        for routine in bot.routines.iter().filter(|routine| chosen.contains(&routine.id)) {
            if let Some(reason) = bring_routine(user, &nano, routine, &names).await? {
                to_do.push(format!("The routine “{}” didn’t come over. {reason}", routine.name));
            }
        }

        to_do.extend(routines_to_do(bot, chosen));

        Ok((nano, to_do))
    })
    .await
}

fn routines_to_do(bot: &NewBot, chosen: &HashSet<String>) -> Vec<String> {
    let routines: Vec<_> = bot
        .routines
        .iter()
        .filter(|routine| chosen.contains(&routine.id))
        .collect();
    let mut to_do: Vec<String> = routines
        .iter()
        .flat_map(|routine| routine.to_do.iter().map(|task| format!("“{}”: {task}", routine.name)))
        .collect();

    if !routines.is_empty() {
        to_do.push(
            "Read its routines and turn on those you want. Turn them off in the other app first, or they run twice."
                .to_owned(),
        );
    }

    to_do
}

/// Add a skill for this nano alone, and return what it's called. One that's there already with the same
/// words is used instead.
async fn bring_skill(user: &User, nano: &Nano, skill: &NewSkill) -> laravel::Result<Result<String, String>> {
    let mut contents = match Contents::read(&skill.name, &skill.description, &skill.steps, Vec::new()) {
        Ok(contents) => contents,
        Err(refusal) => return Ok(Err(refusal.message.to_owned())),
    };
    let there = skills::of(user).await?;

    // An earlier import may have had to give it a number...
    let numbered = format!("{}-", contents.name);

    for known in there.iter().filter(|known| known.active) {
        let is_named_so = known.name == contents.name || known.name.starts_with(&numbered);

        if !is_named_so || known.steps != contents.steps || known.description != contents.description {
            continue;
        }

        if Contents::of(known).await?.files.is_empty() {
            let nano_ids: Vec<u64> = known.nanos.iter().map(|other| other.id).chain([nano.id]).collect();
            skills::share(known, known.all_nanos, &nano_ids).await?;

            return Ok(Ok(known.name.clone()));
        }
    }

    contents.name = free_name(&contents.name, |name| there.iter().any(|known| known.name == *name));

    Ok(
        match skills::add(user, &contents, skills::Author::Import, Some(&[nano.id]), None).await? {
            skills::Saved::Done(_) => Ok(contents.name),
            skills::Saved::Full => Err("You have as many skills as you can have.".to_owned()),
            skills::Saved::Taken | skills::Saved::Stale => Err("You have another one with that name.".to_owned()),
        },
    )
}

/// Add a routine, paused. Returns why it couldn't be.
async fn bring_routine(
    user: &User,
    nano: &Nano,
    routine: &NewRoutine,
    names: &HashMap<&str, String>,
) -> laravel::Result<Option<String>> {
    let starts = Starts {
        when: routine.when.clone().into(),
        only_when: Vec::new(),
        webhook: routine.webhook,
        github: routine.github.clone(),
    };
    // Under the names they have here...
    let used: Vec<&str> = routine
        .skills
        .iter()
        .filter_map(|skill| names.get(skill.as_str()))
        .map(String::as_str)
        .collect();
    let with_skills = format!("{}\n\nSkills to use: {}.", routine.instruction, used.join(", "));
    let instruction = if used.is_empty() || with_skills.chars().count() > MAX_INSTRUCTION {
        &routine.instruction
    } else {
        &with_skills
    };

    Ok(
        match routines::add(nano, user, &routine.name, instruction, starts, routines::Author::Import).await? {
            routines::Saved::Done(_) => None,
            routines::Saved::Full => Some("It has as many as it can have.".to_owned()),
            routines::Saved::Refused(refused) => Some(refused.message.to_owned()),
        },
    )
}

/// Make a group with all its members, or say why not.
async fn make_group(
    user: &User,
    space_id: u64,
    group: &NewGroup,
    ids: &HashMap<&str, u64>,
) -> laravel::Result<Result<u64, String>> {
    let members: Vec<u64> = group
        .members
        .iter()
        .filter_map(|member| ids.get(member.as_str()).copied())
        .collect();

    if members.len() < group.members.len() {
        return Ok(Err("Not all of its nanos came over.".to_owned()));
    }

    if let Some(refusal) = groups::refuse_size(members.len()) {
        return Ok(Err(refusal));
    }

    let wanted: HashSet<u64> = members.iter().copied().collect();
    let same_name = Group::query()
        .filter(Group::space_id.eq(space_id))
        .filter(Group::name.eq(group.name.as_str()))
        .get()
        .await?;

    // These nanos are new, so it can only be from an earlier try...
    for known in same_name {
        let there = groups::members(&known).await?;

        if there.iter().map(|(_, nano)| nano.id).collect::<HashSet<_>>() == wanted {
            return Ok(Ok(known.id));
        }
    }

    Ok(groups::start(space_id, user, &group.name, &members)
        .await?
        .map(|group| group.id))
}

/// The conversation a bot gets, which says whether it was made before. No two nanos can have the same.
fn conversation_id(user: &User, space_id: u64, key: &str, bot: &str) -> String {
    let digest = Sha256::digest(format!("import {} {space_id} {bot} {key}", user.id).as_bytes());
    let hex: String = digest.iter().take(16).map(|byte| format!("{byte:02x}")).collect();

    [&hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..]].join("-")
}

/// A face for each, so they're easy to tell apart.
fn look(index: usize) -> (Color, u32) {
    let colors = [
        Color::Orange,
        Color::Teal,
        Color::Blue,
        Color::Amber,
        Color::Pink,
        Color::Green,
    ];

    (colors[index % colors.len()], index as u32 + 1)
}
