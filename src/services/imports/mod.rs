//! Reads what other apps say about their bots, before anything is made of it. All of it is a stranger's text:
//! it's cut to size, characters nobody can see and whatever looks like a key are taken out, and nothing in it
//! is followed.

mod documents;
pub mod grok_bot;
mod raw;
mod schedules;
mod secrets;

use std::collections::{HashMap, HashSet};

use laravel::time::Timestamp;
use laravel::time::tz::TimeZone;
use serde::Serialize;
use sha2::{Digest, Sha256};

pub use self::documents::MAX_BYTES;
use crate::actions::skills::{MAX_DESCRIPTION, MAX_NAME as MAX_SKILL_NAME, MAX_STEPS, read_name};
use crate::models::{GithubEvent, When};
use crate::services::hidden;

pub const MAX_BOTS: usize = 100;
const MAX_GROUPS: usize = 100;
/// The rest is counted and left out, so a page never has to show more.
const MAX_MEMORIES: usize = 300;
const MAX_SKILLS: usize = 100;
const MAX_ROUTINES: usize = 25;
const MAX_SKIPPED: usize = 50;
const MAX_NAMED: usize = 20;

const MAX_NAME: usize = 60;
const MAX_ROLE: usize = 80;
pub const MAX_JOB: usize = 20_000;
/// The same as on the page where people write one themselves.
const MAX_MEMORY: usize = 1_000;
const MAX_ROUTINE_NAME: usize = 80;
const MAX_INSTRUCTION: usize = 10_000;
/// How much a text about what's left to do quotes.
const MAX_QUOTE: usize = 300;

const NOTHING: &str =
    "There are no bots in this. Send the prompt to one of your bots, then use the file or reply you get back.";
const TOO_MANY: &str = "An import can have up to 100 bots and 100 groups. Import them in parts.";

/// A file as someone sent it.
pub struct File {
    pub name: String,
    pub bytes: Vec<u8>,
}

#[derive(Serialize)]
pub struct Skipped {
    pub name: String,
    pub reason: &'static str,
}

/// Everything in an import that can come over. Each part has an ID, which stays the same for the same files.
#[derive(Serialize)]
pub struct Found {
    pub bots: Vec<NewBot>,
    pub groups: Vec<NewGroup>,
    /// Files that couldn't be read.
    pub skipped: Vec<Skipped>,
    /// Whether there were characters nobody can see.
    pub had_hidden: bool,
}

#[derive(Serialize)]
pub struct NewBot {
    pub id: String,
    pub name: String,
    pub role: String,
    pub job: String,
    pub memories: Vec<NewMemory>,
    pub skills: Vec<NewSkill>,
    pub routines: Vec<NewRoutine>,
    /// What its owner has to do by hand.
    pub to_do: Vec<String>,
    /// What doesn't come over, and why.
    pub left_out: Vec<String>,
    /// Where something looked like a key or a password.
    pub secrets: Vec<String>,
}

#[derive(Serialize)]
pub struct NewMemory {
    pub id: String,
    pub text: String,
}

#[derive(Serialize)]
pub struct NewSkill {
    pub id: String,
    pub name: String,
    pub description: String,
    pub steps: String,
}

#[derive(Serialize)]
pub struct NewRoutine {
    pub id: String,
    pub name: String,
    pub instruction: String,
    pub when: Vec<When>,
    pub webhook: bool,
    pub github: Vec<GithubEvent>,
    /// The skills it used there, by the names they have in this import.
    pub skills: Vec<String>,
    pub to_do: Vec<String>,
}

#[derive(Serialize)]
pub struct NewGroup {
    pub id: String,
    pub name: String,
    /// The IDs of its bots here.
    pub members: Vec<String>,
    /// How many of its members aren't in the import.
    pub missing: usize,
}

impl Found {
    /// Stands for all of it, so a yes only counts for what was on screen.
    pub fn fingerprint(&self) -> String {
        let text = serde_json::json!(self).to_string();

        Sha256::digest(text.as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }
}

/// Read everything someone sent, or say what's wrong with it. Times are in their timezone.
pub fn read(files: &[File], zone: &TimeZone, now: Timestamp) -> Result<Found, &'static str> {
    let documents = documents::read(files)?;
    let mut bots: Vec<raw::Bot> = Vec::new();
    let mut groups: Vec<raw::Group> = Vec::new();

    for export in &documents.exports {
        for bot in grok_bot::bots(export) {
            match bots.iter().position(|known| bot.is_part_of(known)) {
                Some(known) => bots[known].add(bot),
                None if bots.len() == MAX_BOTS => return Err(TOO_MANY),
                None => bots.push(bot),
            }
        }

        for group in grok_bot::groups(export) {
            // Each part of an export may list them all again...
            match groups
                .iter()
                .position(|known| !group.id.is_empty() && known.id == group.id)
            {
                Some(known) => groups[known].members.extend(group.members),
                None if groups.len() == MAX_GROUPS => return Err(TOO_MANY),
                None => groups.push(group),
            }
        }
    }

    if bots.is_empty() {
        let why = documents.skipped.iter().map(|file| file.reason);

        return Err(why
            .into_iter()
            .find(|reason| *reason != documents::NOTHING)
            .unwrap_or(NOTHING));
    }

    let mut skipped = documents.skipped;
    skipped.truncate(MAX_SKIPPED);

    let mut cleaner = Cleaner::default();
    let groups = place(&groups, &bots, &mut cleaner);
    let bots = bots
        .into_iter()
        .enumerate()
        .map(|(index, bot)| tidy(format!("b{index}"), bot, &mut cleaner, zone, now))
        .collect();

    for file in &mut skipped {
        file.name = line(&cleaner.clean(&file.name, ""), MAX_QUOTE);
    }

    Ok(Found {
        bots,
        groups,
        skipped,
        had_hidden: cleaner.had_hidden,
    })
}

/// Takes out what nobody should see, or can.
#[derive(Default)]
struct Cleaner {
    had_hidden: bool,
    /// Where secrets were, for the bot that's being read.
    secrets: Vec<String>,
}

impl Cleaner {
    fn clean(&mut self, text: &str, place: &str) -> String {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        // First, because they could hide a key from what looks for it...
        let mut clean = hidden::strip(&text);
        self.had_hidden |= clean != text;

        if secrets::leave_out(&mut clean) > 0 && !place.is_empty() && !self.secrets.iter().any(|known| known == place) {
            self.secrets.push(place.to_owned());
        }

        clean.trim().to_owned()
    }
}

fn tidy(id: String, bot: raw::Bot, cleaner: &mut Cleaner, zone: &TimeZone, now: Timestamp) -> NewBot {
    let mut left_out = Vec::new();
    let mut to_do = Vec::new();

    let name = line(&cleaner.clean(&bot.name, "its name"), MAX_NAME);
    let title = line(&cleaner.clean(&bot.title, "its role"), usize::MAX);
    let description = cleaner.clean(&bot.description, "its description");
    let instructions = cleaner.clean(&bot.instructions, "its instructions");
    let role = line(if title.is_empty() { &description } else { &title }, MAX_ROLE);
    let mut job = instructions;

    if !description.is_empty() && role != description && !job.contains(&description) {
        job = format!("{description}\n\n{job}").trim().to_owned();
    }

    if job.chars().count() > MAX_JOB {
        job = cut(&job, MAX_JOB).trim().to_owned();
        left_out.push("The end of its instructions, because they can have up to 20,000 characters.".to_owned());
    }

    let memories = memories(&id, &bot.memories, cleaner, &mut left_out);
    let (skills, names) = skills(&id, &bot.skills, cleaner, &mut left_out);
    let routines = routines(&id, bot.routines, &names, cleaner, &mut left_out, zone, now);

    for app in apps(&bot.apps, cleaner) {
        to_do.push(format!("Connect {app}, if you still want it."));
    }

    let files: Vec<String> = bot
        .files
        .iter()
        .map(|file| line(&cleaner.clean(file, ""), MAX_NAME))
        .collect();

    if !files.is_empty() {
        left_out.push(format!("Files on its computer: {}.", listed(&files)));
    }

    NewBot {
        id,
        name: if name.is_empty() { "Unnamed".to_owned() } else { name },
        role,
        job,
        memories,
        skills,
        routines,
        to_do,
        left_out,
        secrets: std::mem::take(&mut cleaner.secrets),
    }
}

fn memories(id: &str, memories: &[String], cleaner: &mut Cleaner, left_out: &mut Vec<String>) -> Vec<NewMemory> {
    let mut known = HashSet::new();
    let mut parts: Vec<String> = memories
        .iter()
        .flat_map(|memory| split(&cleaner.clean(memory, "its memory")))
        .filter(|part| known.insert(part.clone()))
        .collect();

    if parts.len() > MAX_MEMORIES {
        left_out.push(format!(
            "{} of its memories, because an import takes up to {MAX_MEMORIES} for each bot.",
            parts.len() - MAX_MEMORIES
        ));
        parts.truncate(MAX_MEMORIES);
    }

    parts
        .into_iter()
        .enumerate()
        .map(|(index, text)| NewMemory {
            id: format!("{id}.m{index}"),
            text,
        })
        .collect()
}

/// The skills, and what each is called here by the name it had there.
fn skills(
    id: &str,
    skills: &[raw::Skill],
    cleaner: &mut Cleaner,
    left_out: &mut Vec<String>,
) -> (Vec<NewSkill>, HashMap<String, String>) {
    let mut found: Vec<NewSkill> = Vec::new();
    let mut names = HashMap::new();

    for skill in skills {
        let said = line(&cleaner.clean(&skill.name, "the name of a skill"), MAX_QUOTE);
        let place = format!("the skill “{said}”");
        let steps = cleaner.clean(&skill.steps, &place);
        let description = line(&cleaner.clean(&skill.description, &place), MAX_DESCRIPTION);
        let refused = if steps.is_empty() {
            Some("it came without its steps")
        } else if steps.chars().count() > MAX_STEPS {
            Some("its steps have more than 50,000 characters")
        } else if found.len() == MAX_SKILLS {
            Some("a bot can bring up to 100")
        } else {
            None
        };

        if let Some(reason) = refused {
            left_out.push(format!("The skill “{said}”, because {reason}."));

            continue;
        }

        let name = skill_name(&said);

        // Parts of one bot may bring the same one twice...
        if let Some(same) = found
            .iter()
            .find(|known| known.steps == steps && names.get(&said) == Some(&known.name))
        {
            names.insert(said, same.name.clone());

            continue;
        }

        let is_taken = |name: &String| found.iter().any(|known| known.name == *name);
        let name = free_name(&name, is_taken);
        names.insert(said.clone(), name.clone());
        found.push(NewSkill {
            id: format!("{id}.s{}", found.len()),
            name,
            description: if description.is_empty() {
                format!("When it’s about “{}”.", line(&said, MAX_NAME))
            } else {
                description
            },
            steps,
        });
    }

    (found, names)
}

/// A name a skill can have here, as close as it gets to what it was.
fn skill_name(said: &str) -> String {
    let words: String = said
        .chars()
        .map(|char| if char.is_alphanumeric() { char } else { ' ' })
        .collect();
    let cut: String = words.trim().chars().take(MAX_SKILL_NAME).collect();

    read_name(&cut).unwrap_or_else(|| "imported-skill".to_owned())
}

/// The name itself, or the first with a number that nothing else has.
pub fn free_name(name: &str, is_taken: impl Fn(&String) -> bool) -> String {
    let start: String = name.chars().take(MAX_SKILL_NAME - 4).collect();

    std::iter::once(name.to_owned())
        .chain((2..=999).map(|number| format!("{}-{number}", start.trim_end_matches('-'))))
        .find(|name| !is_taken(name))
        .unwrap_or_else(|| name.to_owned())
}

fn routines(
    id: &str,
    routines: Vec<raw::Routine>,
    names: &HashMap<String, String>,
    cleaner: &mut Cleaner,
    left_out: &mut Vec<String>,
    zone: &TimeZone,
    now: Timestamp,
) -> Vec<NewRoutine> {
    let mut found: Vec<NewRoutine> = Vec::new();
    let mut known: Vec<raw::Routine> = Vec::new();

    for routine in routines {
        if known.contains(&routine) {
            continue;
        }

        let said = line(&cleaner.clean(&routine.name, "the name of a routine"), MAX_ROUTINE_NAME);
        let place = format!("the routine “{said}”");
        let instruction = cleaner.clean(&routine.instruction, &place);
        let used = routine
            .skills
            .iter()
            .filter_map(|skill| names.get(&line(skill, MAX_QUOTE)))
            .cloned()
            .collect();
        let refused = if instruction.is_empty() {
            Some("it came without an instruction".to_owned())
        } else if instruction.chars().count() > MAX_INSTRUCTION {
            Some("its instruction has more than 10,000 characters".to_owned())
        } else if found.len() == MAX_ROUTINES {
            Some(format!("a nano can have up to {MAX_ROUTINES}"))
        } else {
            None
        };

        if let Some(reason) = refused {
            left_out.push(format!("The routine “{said}”, because {reason}."));

            continue;
        }

        let details = raw::Routine {
            cron: cleaner.clean(&routine.cron, &place),
            said: line(&cleaner.clean(&routine.said, &place), MAX_QUOTE),
            timezone: line(&cleaner.clean(&routine.timezone, &place), MAX_NAME),
            details: line(&cleaner.clean(&routine.details, &place), MAX_QUOTE),
            trigger: line(&cleaner.clean(&routine.trigger, &place), MAX_NAME),
            ..raw::Routine::default()
        };
        let starts = schedules::read(&details, zone, now);

        found.push(NewRoutine {
            id: format!("{id}.r{}", found.len()),
            name: if said.is_empty() { "Unnamed".to_owned() } else { said },
            instruction,
            when: starts.when.into_iter().collect(),
            webhook: starts.webhook,
            github: starts.github,
            skills: used,
            to_do: starts.to_do,
        });
        known.push(routine);
    }

    found
}

/// The groups, with their members by the IDs they get here.
fn place(groups: &[raw::Group], bots: &[raw::Bot], cleaner: &mut Cleaner) -> Vec<NewGroup> {
    let position = |member: &str| {
        let by_id = bots.iter().position(|bot| bot.id == member);

        by_id.or_else(|| {
            bots.iter()
                .position(|bot| bot.name.to_lowercase() == member.to_lowercase())
        })
    };

    groups
        .iter()
        .enumerate()
        .map(|(index, group)| {
            let mut members = Vec::new();
            let mut missing = HashSet::new();

            for member in &group.members {
                match position(member) {
                    Some(bot) if !members.contains(&format!("b{bot}")) => members.push(format!("b{bot}")),
                    Some(_) => {}
                    None => {
                        missing.insert(member);
                    }
                }
            }

            let name = line(&cleaner.clean(&group.name, ""), MAX_NAME);

            NewGroup {
                id: format!("g{index}"),
                name: if name.is_empty() { "Unnamed".to_owned() } else { name },
                members,
                missing: missing.len(),
            }
        })
        .collect()
}

/// Each app once, with where it is if that's an address on the internet.
fn apps(apps: &[(String, String)], cleaner: &mut Cleaner) -> Vec<String> {
    let mut found = Vec::new();

    for (name, address) in apps {
        let name = line(&cleaner.clean(name, "the name of an app"), MAX_NAME);
        // Anything else in the address may be a key...
        let host = url::Url::parse(address)
            .ok()
            .and_then(|url| url.host_str().map(str::to_owned))
            .map(|host| cleaner.clean(&host, ""));
        let app = match host {
            Some(host) if name.is_empty() => host,
            Some(host) => format!("{name} ({host})"),
            None => name,
        };

        if !app.is_empty() && !found.contains(&app) {
            found.push(app);
        }
    }

    found.truncate(MAX_SKILLS);

    found
}

/// A few names, and how many more there are.
fn listed(names: &[String]) -> String {
    let shown = names.iter().take(MAX_NAMED).cloned().collect::<Vec<_>>().join(", ");

    match names.len().saturating_sub(MAX_NAMED) {
        0 => shown,
        more => format!("{shown} and {more} more"),
    }
}

/// A text on one line, up to so many characters.
fn line(text: &str, limit: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");

    cut(&line, limit).trim().to_owned()
}

fn cut(text: &str, limit: usize) -> &str {
    text.char_indices().nth(limit).map_or(text, |(at, _)| &text[..at])
}

/// A long memory in parts, each up to a paragraph, a line, a sentence or at least a word.
fn split(text: &str) -> Vec<String> {
    let mut parts = Vec::new();
    let mut rest = text.trim();

    while !rest.is_empty() {
        let mut part = cut(rest, MAX_MEMORY);

        if part.len() < rest.len() {
            let end = ["\n\n", "\n", ". ", " "]
                .iter()
                .filter_map(|end| part.rfind(end).map(|at| at + end.trim_end().len()))
                // Not too short, or there would be many of them...
                .find(|at| *at > part.len() / 2);

            part = &part[..end.unwrap_or(part.len())];
        }

        parts.push(part.trim().to_owned());
        rest = rest[part.len()..].trim_start();
    }

    parts
}

#[cfg(test)]
mod tests;
