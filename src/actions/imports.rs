use std::collections::{HashMap, HashSet};
use std::future::Future;

use laravel::cache;
use laravel::prelude::*;
use laravel::task;
use laravel::time::Timestamp;
use laravel::time::tz::TimeZone;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::{Mutex, MutexGuard, Semaphore, SemaphorePermit};

use crate::actions::devices::Login;
use crate::actions::nanos::{Edit, Profile};
use crate::actions::routines::{self, Starts};
use crate::actions::skills::{self, Contents};
use crate::actions::{groups, memories, nanos, spaces, welcome};
use crate::models::{Group, Nano, User};
use crate::services::feed::Feed;
use crate::services::imports::{self, File, Found, Look, NewBot, NewGroup, NewRoutine, NewSkill, Source, free_name};

/// What was said about a nano when it was made, in case the answer got lost.
#[derive(Deserialize, Serialize)]
struct Earlier {
    ticked: Vec<String>,
    to_do: Vec<String>,
}

const NOT_THERE: &str = "You’re not in this space any more.";

/// How many characters a routine's instruction can have, with the skills it uses.
const MAX_INSTRUCTION: usize = 10_000;

const ALREADY: &str = "It was here already, so nothing was added or taken away this time.";

const READ_ROUTINES: &str = "Read its routines and turn on those you want. If they’re still on where they came from, \
                             turn them off there first, or they run twice.";

/// Reading one can take a lot of memory.
static READING: Semaphore = Semaphore::const_new(1);

/// Two that make the same nanos at once would make them twice.
static MAKING: Mutex<()> = Mutex::const_new(());

/// Keep everyone from making nanos of an import, for as long as this is kept.
pub async fn hold() -> MutexGuard<'static, ()> {
    MAKING.lock().await
}

/// Wait to go through a lot of text. Keep this for as long as that takes.
pub async fn turn() -> laravel::Result<SemaphorePermit<'static>> {
    Ok(READING.acquire().await?)
}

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

/// Read what someone sent. Nothing is saved. The files are only loaded once it's their turn, or those of
/// everyone who waits would take up memory.
pub async fn read(
    user: &User,
    files: impl Future<Output = laravel::Result<Vec<File>>>,
    from: Source,
) -> laravel::Result<Result<Found, &'static str>> {
    in_turn(files, from, user.zone(), laravel::now().timestamp()).await
}

async fn in_turn(
    files: impl Future<Output = laravel::Result<Vec<File>>>,
    from: Source,
    zone: TimeZone,
    now: Timestamp,
) -> laravel::Result<Result<Found, &'static str>> {
    let room = turn().await?;
    let files = files.await?;

    // Nothing stops this once it has started, so it keeps its place even if whoever asked is gone...
    Ok(task::spawn_blocking(move || {
        let _room = room;

        imports::read(&files, from, &zone, now)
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
/// Every routine is paused, and nothing is connected. With the same `key`, a nano that's there already stays
/// as it is, and the answer is the one from the first time. If they're logged out meanwhile, it stops there.
pub async fn make(
    user: &User,
    login: Login,
    space_id: u64,
    found: Found,
    chosen: HashSet<String>,
    key: String,
) -> laravel::Result<Outcome> {
    let user = user.clone();

    // It goes on if whoever asked closes the page...
    task::spawn(async move {
        let _one_at_a_time = hold().await;

        let outcome = make_all(&user, &login, space_id, &found, &chosen, &key).await;
        laravel::resolve::<Feed>().await?.space_changed(space_id);

        outcome
    })
    .await?
}

async fn make_all(
    user: &User,
    login: &Login,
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
        let (id, problem, to_do) = match make_one(user, login, space_id, bot, index, chosen, &conversation_id).await {
            Ok(Err(refusal)) => (None, Some(refusal.to_owned()), Vec::new()),
            Ok(Ok((nano, to_do))) => {
                feed.changed(&nano);
                ids.insert(bot.id.as_str(), nano.id);

                (Some(nano.id), None, to_do)
            }
            Err(error) => {
                // Nothing else can be made either...
                login.ensure().await?;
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
        let (id, problem) = match make_group(user, login, space_id, group, &ids).await {
            Ok(Ok(id)) => (Some(id), None),
            Ok(Err(refusal)) => (None, Some(refusal)),
            Err(error) => {
                // Nothing else can be made either...
                login.ensure().await?;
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

    Ok(Outcome {
        nanos: made,
        groups: made_groups,
    })
}

/// One nano with everything it brings, or nothing of it. Returns what its owner still has to do.
async fn make_one(
    user: &User,
    login: &Login,
    space_id: u64,
    bot: &NewBot,
    index: usize,
    chosen: &HashSet<String>,
    conversation_id: &str,
) -> laravel::Result<Result<(Nano, Vec<String>), &'static str>> {
    login
        .transaction(async || {
            // They may have left while the others were made...
            if spaces::role(user, space_id).await?.is_none() {
                return Ok(Err(NOT_THERE));
            }

            let ticked = ticked(bot, chosen);
            let answer = format!("import-{conversation_id}");
            let made_before = Nano::query()
                .filter(Nano::conversation_id.eq(conversation_id))
                .first()
                .await?;

            // Its owner may have changed it since, so nothing is added to it...
            if let Some(nano) = made_before {
                let to_do = match cache::get::<Earlier>(&answer).await? {
                    Some(earlier) if earlier.ticked == ticked => earlier.to_do,
                    Some(earlier) => [vec![ALREADY.to_owned()], earlier.to_do].concat(),
                    None => vec![ALREADY.to_owned()],
                };

                return Ok(Ok((nano, to_do)));
            }

            let look = bot.look.clone().unwrap_or_else(|| {
                let (color, glyph) = nanos::look(index);

                Look {
                    color: color.to_owned(),
                    glyph,
                    picture: None,
                }
            });
            let profile = Profile {
                name: bot.name.clone(),
                role: bot.role.clone(),
                job: bot.job.clone(),
                color: look.color,
                glyph: look.glyph,
                picture: look.picture,
            };
            let mut nano = nanos::hire_into(user, space_id, profile, conversation_id).await?;

            if !bot.introduction.is_empty() {
                let edit = Edit {
                    introduction: Some(bot.introduction.clone()),
                    ..Edit::default()
                };
                nano = nanos::write(&nano, user.into(), &edit).await?;
            }

            welcome::end(user).await?;
            let mut to_do = bot.to_do.clone();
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
                        to_do.extend(skill.to_do.iter().map(|task| format!("“{name}”: {task}")));
                        names.insert(skill.name.as_str(), name);
                    }
                    Err(reason) => to_do.push(format!("The skill “{}” didn’t come over. {reason}", skill.name)),
                }
            }

            for (there, here) in renamed(bot, &names, chosen) {
                to_do.push(format!(
                    "The skill “{there}” is called “{here}” here, because you had another one with its name. Change \
                     that where its instructions, skills or routines mention it."
                ));
            }

            let mut has_routines = false;

            for routine in bot.routines.iter().filter(|routine| chosen.contains(&routine.id)) {
                match bring_routine(user, &nano, routine, &names).await? {
                    Ok(tasks) => {
                        has_routines = true;
                        to_do.extend(tasks.iter().map(|task| format!("“{}”: {task}", routine.name)));
                    }
                    Err(reason) => to_do.push(format!("The routine “{}” didn’t come over. {reason}", routine.name)),
                }
            }

            if has_routines {
                to_do.push(READ_ROUTINES.to_owned());
            }

            // Two routines can have the same name...
            let mut said = HashSet::new();
            to_do.retain(|task| said.insert(task.clone()));

            let earlier = Earlier { ticked, to_do };
            cache::put(&answer, &earlier, 1.day()).await?;

            Ok(Ok((nano, earlier.to_do)))
        })
        .await
}

/// The skills that got another name here, if something that comes over mentions one by its old name.
fn renamed<'a>(bot: &'a NewBot, names: &'a HashMap<&str, String>, chosen: &HashSet<String>) -> Vec<(&'a str, &'a str)> {
    let routines = bot.routines.iter().filter(|routine| chosen.contains(&routine.id));
    let skills = bot.skills.iter().filter(|skill| chosen.contains(&skill.id));
    let texts: Vec<&str> = routines
        .map(|routine| routine.instruction.as_str())
        .chain(skills.map(|skill| skill.steps.as_str()))
        .chain([bot.job.as_str()])
        .collect();

    bot.skills
        .iter()
        .filter_map(|skill| Some((skill.name.as_str(), names.get(skill.name.as_str())?.as_str())))
        .filter(|(there, here)| there != here && texts.iter().any(|text| text.contains(there)))
        .collect()
}

/// The parts of a bot that come over.
fn ticked(bot: &NewBot, chosen: &HashSet<String>) -> Vec<String> {
    let memories = bot.memories.iter().map(|memory| &memory.id);
    let skills = bot.skills.iter().map(|skill| &skill.id);
    let routines = bot.routines.iter().map(|routine| &routine.id);

    memories
        .chain(skills)
        .chain(routines)
        .filter(|id| chosen.contains(*id))
        .cloned()
        .collect()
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

/// Add a routine, paused. Returns what's left to do for it, or why it couldn't be added.
async fn bring_routine(
    user: &User,
    nano: &Nano,
    routine: &NewRoutine,
    names: &HashMap<&str, String>,
) -> laravel::Result<Result<Vec<String>, String>> {
    let mut to_do = routine.to_do.clone();
    let starts = Starts {
        when: routine.when.clone().into(),
        only_when: routine.only_when.clone(),
        webhook: routine.webhook,
        github: routine.github.clone(),
        ..Starts::default()
    };
    // Under the names they have here...
    let (used, missing): (Vec<&String>, Vec<&String>) = routine
        .skills
        .iter()
        .partition(|skill| names.contains_key(skill.as_str()));
    let used: Vec<&str> = used.iter().map(|skill| names[skill.as_str()].as_str()).collect();
    let used = used.join(", ");
    let with_skills = format!("{}\n\nSkills to use: {used}.", routine.instruction);
    let mut instruction = &routine.instruction;

    if used.is_empty() {
        // There's nothing to add...
    } else if with_skills.chars().count() > MAX_INSTRUCTION {
        to_do.push(format!(
            "There’s no room in its instruction to name the skills it uses: {used}."
        ));
    } else {
        instruction = &with_skills;
    }

    if !missing.is_empty() {
        let missing: Vec<&str> = missing.into_iter().map(String::as_str).collect();
        to_do.push(format!("It used skills that didn’t come over: {}.", missing.join(", ")));
    }

    Ok(
        match routines::add(nano, user, &routine.name, instruction, starts, routines::Author::Import).await? {
            routines::Saved::Done(_) => Ok(to_do),
            routines::Saved::Full => Err("It has as many as it can have.".to_owned()),
            routines::Saved::Refused(refused) => Err(refused.message.to_owned()),
        },
    )
}

/// Make a group with all its members, or say why not.
async fn make_group(
    user: &User,
    login: &Login,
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

    login
        .transaction(async || {
            if spaces::role(user, space_id).await?.is_none() {
                return Ok(Err(NOT_THERE.to_owned()));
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
        })
        .await
}

/// The conversation a bot gets, which says whether it was made before. No two nanos can have the same.
fn conversation_id(user: &User, space_id: u64, key: &str, bot: &str) -> String {
    let digest = Sha256::digest(format!("import {} {space_id} {bot} {key}", user.id).as_bytes());
    let hex: String = digest.iter().take(16).map(|byte| format!("{byte:02x}")).collect();

    [&hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..]].join("-")
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    /// Each may need a lot of memory, so many at once could use it all up.
    #[tokio::test]
    async fn files_are_loaded_one_import_at_a_time() {
        let is_loaded = Cell::new(false);
        let load = async {
            is_loaded.set(true);

            std::future::pending().await
        };
        let other = READING.acquire().await.expect("its turn");
        let mut read = Box::pin(in_turn(load, Source::GrokBot, TimeZone::UTC, Timestamp::UNIX_EPOCH));

        // As far as each gets without waiting...
        tokio::select! { biased; _ = &mut read => {}, () = async {} => {} }
        assert!(!is_loaded.get());

        drop(other);
        tokio::select! { biased; _ = &mut read => {}, () = async {} => {} }
        assert!(is_loaded.get());
    }
}
