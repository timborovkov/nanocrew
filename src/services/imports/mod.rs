//! Reads what other apps say about their bots, before anything is made of it. All of it is a stranger's text:
//! it's cut to size, characters nobody can see and whatever looks like a key are taken out, and nothing in it
//! is followed.

mod documents;
pub mod grok_bot;
mod homes;
pub mod nano_file;
mod raw;
mod schedules;
pub mod secrets;

use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::time::{Duration, Instant};

use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::time::tz::TimeZone;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub use self::documents::MAX_BYTES;
use crate::actions::skills::{MAX_DESCRIPTION, MAX_NAME as MAX_SKILL_NAME, MAX_STEPS, read_name};
use crate::models::{GithubEvent, PICTURES, When, Words};
use crate::services::hidden;

pub const MAX_BOTS: usize = 100;
const MAX_GROUPS: usize = 100;
/// The rest is counted and left out, so a page never has to show more.
const MAX_MEMORIES: usize = 300;
const MAX_SKILLS: usize = 100;
const MAX_ROUTINES: usize = 25;
const MAX_SKIPPED: usize = 50;
/// How many things that start a routine are looked at.
const MAX_STARTS: usize = 10;
const MAX_NAMED: usize = 20;
/// How many lines a list of what's left out or left to do has, for each bot.
const MAX_LINES: usize = 50;

const MAX_NAME: usize = 60;
const MAX_ROLE: usize = 80;
const MAX_INTRODUCTION: usize = 200;
/// For one line about what's left to do, which can have names from the files in it.
const MAX_LINE: usize = 500;
const MAX_JOB: usize = 20_000;
/// The same as on the page where people write one themselves.
const MAX_MEMORY: usize = 1_000;
const MAX_ROUTINE_NAME: usize = 80;
const MAX_INSTRUCTION: usize = 10_000;
/// How much a text about what's left to do quotes.
const MAX_QUOTE: usize = 300;

/// What to send to any other assistant, so that it writes down what it knows in the same form.
pub const ASSISTANT_PROMPT: &str = include_str!("assistant.md");

const TOO_SLOW: &str = "This import takes too long to read. Import it in parts.";
const TOO_MANY: &str = "An import can have up to 100 bots and 100 groups. Import them in parts.";

/// How long reading one may take. It's far more than any real one needs.
const MAX_TIME: Duration = Duration::from_secs(30);

/// The app an import is from.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    GrokBot,
    Openclaw,
    Hermes,
    /// A nano that someone saved as a file.
    Nanocrew,
    /// Any other assistant that can answer a prompt.
    Assistant,
}

impl Source {
    /// What's said about an import with nobody in it.
    fn nothing(self) -> &'static str {
        match self {
            Self::GrokBot => {
                "There are no bots in this. Send the prompt to one of your bots, then use the file or reply you get back."
            }
            Self::Openclaw => {
                "There’s no OpenClaw agent in this. Choose the .openclaw folder, or an agent’s workspace, which has a \
                 SOUL.md."
            }
            Self::Hermes => "There’s no Hermes agent in this. Choose the .hermes folder, which has a SOUL.md.",
            Self::Nanocrew => "There’s no nano in this. Choose the file that ends in .nano.json.",
            Self::Assistant => {
                "There’s no assistant in this. Send it the prompt, then use the whole reply you get back."
            }
        }
    }
}

/// How much text may be looked through for keys. It's more than all agents of a folder can have together, with
/// what they share, so only a mistake here could take more.
const MAX_CLEANED: usize = MAX_BYTES * 5;
/// How much may be kept of what was read, with the names of its fields, which take the most room in a long list of
/// short things.
const MAX_READ: usize = MAX_CLEANED + documents::MAX_VALUES * 100;

/// Shorter texts are cleaned faster than they're looked up.
const MIN_KNOWN: usize = 1_000;

/// How much of a bot's instructions the page shows by itself.
const SHOWN_CHARS: usize = 600;
const SHOWN_LINES: usize = 12;

/// A file as someone sent it.
pub struct File {
    pub name: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Eq, Hash, PartialEq, Serialize)]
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
    /// What looked like a key or a password, and where, outside of the bots.
    pub secrets: Vec<String>,
}

#[derive(Serialize)]
pub struct NewBot {
    pub id: String,
    pub name: String,
    pub role: String,
    /// What other nanos hear about it.
    pub introduction: String,
    pub job: String,
    /// Only from a nano's file. Any other bot gets one of ours.
    pub look: Option<Look>,
    pub memories: Vec<NewMemory>,
    pub skills: Vec<NewSkill>,
    pub routines: Vec<NewRoutine>,
    /// What its owner has to do by hand.
    pub to_do: Vec<String>,
    /// What doesn't come over, and why.
    pub left_out: Vec<String>,
    /// What looked like a key or a password, and where.
    pub secrets: Vec<String>,
}

/// How a nano looks, as pages know it.
#[derive(Clone, Serialize)]
pub struct Look {
    pub color: String,
    pub glyph: u32,
    /// One of `PICTURES`.
    pub picture: Option<String>,
}

impl Look {
    /// None if something in it isn't a colour or a character of ours.
    fn read(look: &nano_file::FileLook) -> Option<Self> {
        let digits = look.color.strip_prefix('#')?;
        let is_color = digits.len() == 6 && digits.bytes().all(|byte| byte.is_ascii_hexdigit());
        let is_known = look
            .character
            .as_deref()
            .is_none_or(|character| PICTURES.contains(&character));

        (is_color && is_known).then(|| Self {
            color: look.color.clone(),
            glyph: look.pattern,
            picture: look.character.clone(),
        })
    }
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
    /// What its owner has to do once it came over.
    pub to_do: Vec<String>,
}

#[derive(Serialize)]
pub struct NewRoutine {
    pub id: String,
    pub name: String,
    pub instruction: String,
    pub when: Vec<When>,
    pub webhook: bool,
    pub github: Vec<GithubEvent>,
    /// What an event has to hold one of.
    pub only_when: Vec<String>,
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

impl NewBot {
    /// Whether the page only shows the start of its instructions until someone asks for all of them. It
    /// counts the same way, in `imports.ts`.
    pub fn is_cut_short(&self) -> bool {
        self.job.chars().count() > SHOWN_CHARS || self.job.lines().count() > SHOWN_LINES
    }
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
pub fn read(files: &[File], from: Source, zone: &TimeZone, now: Timestamp) -> Result<Found, &'static str> {
    read_until(files, from, zone, now, Instant::now() + MAX_TIME)
}

fn read_until(
    files: &[File],
    from: Source,
    zone: &TimeZone,
    now: Timestamp,
    until: Instant,
) -> Result<Found, &'static str> {
    let all = match from {
        Source::GrokBot | Source::Assistant => exported(files, until)?,
        Source::Openclaw | Source::Hermes | Source::Nanocrew => {
            let (bots, skipped) = match from {
                Source::Nanocrew => nano_file::read(files, until)?,
                _ => homes::read(files, from, until)?,
            };
            let mut room = raw::Room(MAX_READ);

            if !bots.iter().all(|bot| room.takes(bot)) {
                return Err(TOO_SLOW);
            }

            Everything {
                bots,
                skipped,
                ..Everything::default()
            }
        }
    };

    if all.bots.is_empty() {
        let why = all.skipped.iter().map(|file| file.reason);

        return Err(why
            .into_iter()
            .find(|reason| !documents::NOT_FOR_US.contains(reason))
            .unwrap_or(from.nothing()));
    }

    let mut cleaner = Cleaner::new(until);
    let groups = place(&all.groups, &all.bots, &mut cleaner);
    let long = std::mem::take(&mut cleaner.cut).into_iter().map(|name| Skipped {
        name,
        reason: "It’s too long, so its end is missing.",
    });
    let skipped = skipped(all.skipped.into_iter().chain(long).collect(), &mut cleaner);
    let secrets = std::mem::take(&mut cleaner.secrets);
    let mut room = raw::Room(MAX_CLEANED);
    let mut found = Vec::new();

    for (index, bot) in all.bots.into_iter().enumerate() {
        let bot = tidy(format!("b{index}"), bot, &mut cleaner, zone, now);

        if cleaner.is_late || !room.takes(&bot) {
            return Err(TOO_SLOW);
        }

        found.push(bot);
    }

    Ok(Found {
        bots: found,
        groups,
        skipped,
        had_hidden: cleaner.had_hidden,
        secrets,
    })
}

/// What an import says, before any of it is checked.
#[derive(Default)]
struct Everything {
    bots: Vec<raw::Bot>,
    groups: Vec<raw::Group>,
    skipped: Vec<Skipped>,
}

/// Put together what's in the files that bots wrote.
fn exported(files: &[File], until: Instant) -> Result<Everything, &'static str> {
    let documents = documents::read(files, until)?;
    let mut parts: HashMap<(String, String), usize> = HashMap::new();
    let mut others = Vec::new();
    let mut bots: Vec<raw::Bot> = Vec::new();
    let mut groups: Vec<raw::Group> = Vec::new();
    let mut room = raw::Room(MAX_READ);

    for export in &documents.exports {
        for bot in grok_bot::bots(export) {
            if !room.takes(&bot) || Instant::now() > until {
                return Err(TOO_SLOW);
            }

            let whole = bot.whole();

            match whole.as_ref().and_then(|whole| parts.get(whole)) {
                Some(known) => bots[*known].add(bot),
                None if bots.len() == MAX_BOTS => return Err(TOO_MANY),
                None => {
                    parts.extend(whole.map(|whole| (whole, bots.len())));
                    bots.push(bot);
                }
            }
        }

        others.extend(grok_bot::others(export));

        for group in grok_bot::groups(export) {
            if !room.takes(&group) || Instant::now() > until {
                return Err(TOO_SLOW);
            }

            if !group.unknown.is_empty() {
                let name: String = group.name.chars().take(MAX_NAME).collect();
                others.push(format!("The group “{name}”: {}", group.unknown.join(", ")));
            }

            // Each part of an export may list them all again...
            match groups
                .iter()
                .position(|known| !group.id.is_empty() && known.id == group.id && known.name == group.name)
            {
                Some(known) => groups[known].members.extend(group.members),
                None if groups.len() == MAX_GROUPS => return Err(TOO_MANY),
                None => groups.push(group),
            }
        }
    }

    let others = others.into_iter().map(|name| Skipped {
        name,
        reason: "Nanocrew doesn’t know what this is.",
    });

    Ok(Everything {
        bots,
        groups,
        skipped: documents.skipped.into_iter().chain(others).collect(),
    })
}

/// The files and other things that couldn't be read, with a count of those there's no room for.
fn skipped(files: Vec<Skipped>, cleaner: &mut Cleaner) -> Vec<Skipped> {
    let mut files = distinct(files);
    let more = files.len().saturating_sub(MAX_SKIPPED);
    files.truncate(MAX_SKIPPED);

    for file in &mut files {
        file.name = line(&cleaner.clean(&file.name, "the name of a file"), MAX_QUOTE);
    }

    if more > 0 {
        files.push(Skipped {
            name: format!("{more} more"),
            reason: "They were left out too.",
        });
    }

    files
}

/// Takes out what nobody should see, or can.
struct Cleaner {
    had_hidden: bool,
    /// Where secrets were, and what was cut, for the bot that's being read.
    secrets: Vec<String>,
    cut: Vec<String>,
    /// When to stop, whatever is left.
    until: Instant,
    /// How much more it may go through.
    room: usize,
    is_late: bool,
    /// Long texts it went through already. A hundred agents can share one.
    known: HashMap<[u8; 32], Cleaned>,
}

#[derive(Clone)]
struct Cleaned {
    text: String,
    found: Vec<&'static str>,
    had_hidden: bool,
}

impl Cleaner {
    fn new(until: Instant) -> Self {
        Self {
            had_hidden: false,
            secrets: Vec::new(),
            cut: Vec::new(),
            until,
            room: MAX_CLEANED,
            is_late: false,
            known: HashMap::new(),
        }
    }

    fn clean(&mut self, text: &str, place: &str) -> String {
        self.is_late |= Instant::now() > self.until || text.len() > self.room;

        // Nothing of it will be used...
        if self.is_late {
            return String::new();
        }

        self.room -= text.len();

        let key = (text.len() > MIN_KNOWN).then(|| Sha256::digest(text.as_bytes()).into());
        let known = key.and_then(|key: [u8; 32]| self.known.get(&key)).cloned();

        let Some(clean) = known.or_else(|| Cleaned::of(text, self.until)) else {
            self.is_late = true;

            return String::new();
        };

        if let Some(key) = key {
            self.known.entry(key).or_insert_with(|| clean.clone());
        }

        self.had_hidden |= clean.had_hidden;

        for kind in clean.found {
            note(&mut self.secrets, &format!("{kind} in {place}"));
        }

        clean.text
    }

    /// A text on one line. If its end has to go, that gets said.
    fn line(&mut self, text: &str, place: &str, limit: usize) -> String {
        let whole = line(&self.clean(text, place), usize::MAX);
        let short = line(&whole, limit);

        if short.len() < whole.len() {
            note(&mut self.cut, place);
        }

        short
    }
}

impl Cleaned {
    /// None if there isn't enough time.
    fn of(text: &str, until: Instant) -> Option<Self> {
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        // First, because they could hide a key from what looks for it...
        let mut clean = hidden::strip(&text);
        let had_hidden = clean != text;
        let found = distinct(secrets::leave_out(&mut clean, until)?);

        Some(Self {
            text: without_gaps(clean.trim()),
            found,
            had_hidden,
        })
    }
}

/// A text with no more than one empty line in a row, so nothing in it is far below where it seems to end.
fn without_gaps(text: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut empty = 0;

    for (at, line) in text.split('\n').enumerate() {
        empty = if line.trim().is_empty() { empty + 1 } else { 0 };

        if empty > 1 {
            continue;
        }

        if at > 0 {
            kept.push('\n');
        }

        kept.push_str(line);
    }

    kept
}

/// Add a place, unless it's there already or there are too many.
fn note(places: &mut Vec<String>, place: &str) {
    if places.len() < MAX_LINES && !places.iter().any(|known| known == place) {
        places.push(place.to_owned());
    }
}

fn tidy(id: String, bot: raw::Bot, cleaner: &mut Cleaner, zone: &TimeZone, now: Timestamp) -> NewBot {
    let mut left_out = bot.left_out;
    let mut to_do = bot.to_do;

    let name = cleaner.line(&bot.name, "its name", MAX_NAME);
    let title = cleaner.line(&bot.title, "its role", MAX_ROLE);
    let introduction = cleaner.line(&bot.introduction, nano_file::INTRODUCTION, MAX_INTRODUCTION);
    let description = joined(bot.descriptions, cleaner, "its description");
    let mut job = joined(bot.instructions, cleaner, "its instructions");
    let role = if title.is_empty() {
        line(&description, MAX_ROLE)
    } else {
        title
    };

    if !description.is_empty() && role != description && !job.contains(&description) {
        job = format!("{description}\n\n{job}").trim().to_owned();
    }

    if job.chars().count() > MAX_JOB {
        job = cut(&job, MAX_JOB).trim().to_owned();
        left_out.push("The end of its instructions, because they can have up to 20,000 characters.".to_owned());
    }

    let memories = memories(&id, bot.memories, cleaner, &mut left_out);
    let (skills, names) = skills(&id, bot.skills, cleaner, &mut left_out);
    let routines = routines(&id, bot.routines, &names, cleaner, &mut left_out, zone, now);

    for app in apps(bot.apps, cleaner, &mut left_out) {
        to_do.push(format!("Connect {app}, if you still want it."));
    }

    if !bot.files.is_empty() {
        let files = listed(bot.files, cleaner, "the name of a file on its computer");
        left_out.push(format!("Files on its computer: {files}."));
    }

    if !bot.unknown.is_empty() {
        let fields = listed(bot.unknown, cleaner, "the name of something Nanocrew doesn’t know");
        left_out.push(format!("What Nanocrew doesn’t know: {fields}."));
    }

    let to_do = shorten(to_do)
        .iter()
        .map(|task| cleaner.line(task, "what’s left to do", MAX_LINE))
        .collect();
    let cut = std::mem::take(&mut cleaner.cut);

    if !cut.is_empty() {
        left_out.push(format!("The end of what was too long: {}.", cut.join(", ")));
    }

    NewBot {
        id,
        name: if name.is_empty() { "Unnamed".to_owned() } else { name },
        role,
        introduction,
        job,
        look: bot.look,
        memories,
        skills,
        routines,
        to_do,
        left_out: shorten(left_out),
        secrets: std::mem::take(&mut cleaner.secrets),
    }
}

/// Texts that belong together, without those that are in there already.
fn joined(parts: Vec<String>, cleaner: &mut Cleaner, place: &str) -> String {
    let parts: Vec<String> = distinct(parts).iter().map(|part| cleaner.clean(part, place)).collect();
    // With so many it would take long, and they'd be cut anyway...
    let look = parts.len() <= MAX_NAMED;
    let kept: Vec<&str> = parts
        .iter()
        .enumerate()
        .filter(|(at, part)| {
            let is_in = |(other, text): (usize, &String)| {
                other != *at && text.contains(part.as_str()) && (text.len() > part.len() || other < *at)
            };

            !part.is_empty() && !(look && parts.iter().enumerate().any(is_in))
        })
        .map(|(_, part)| part.as_str())
        .collect();

    kept.join("\n\n")
}

/// Each only once, in the order they came.
fn distinct<T: Clone + Eq + Hash>(items: Vec<T>) -> Vec<T> {
    let mut known = HashSet::new();

    items.into_iter().filter(|item| known.insert(item.clone())).collect()
}

/// A list that a page can show, with a count of what's not on it.
fn shorten(lines: Vec<String>) -> Vec<String> {
    let mut lines = distinct(lines);
    let more = lines.len().saturating_sub(MAX_LINES);

    if more > 0 {
        lines.truncate(MAX_LINES);
        lines.push(format!("{more} more like these."));
    }

    lines
}

fn memories(id: &str, memories: Vec<String>, cleaner: &mut Cleaner, left_out: &mut Vec<String>) -> Vec<NewMemory> {
    let mut memories = distinct(memories);
    // Before anything else is done with them...
    let mut more = memories.len().saturating_sub(MAX_MEMORIES);
    memories.truncate(MAX_MEMORIES);

    let parts = memories
        .iter()
        .flat_map(|memory| split(&cleaner.clean(memory, "its memory")));
    let mut parts = distinct(parts.collect());
    more += parts.len().saturating_sub(MAX_MEMORIES);
    parts.truncate(MAX_MEMORIES);

    if more > 0 {
        left_out.push(format!(
            "{more} of its memories, because an import takes up to {MAX_MEMORIES} for each bot."
        ));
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
    skills: Vec<raw::Skill>,
    cleaner: &mut Cleaner,
    left_out: &mut Vec<String>,
) -> (Vec<NewSkill>, HashMap<String, String>) {
    let mut found: Vec<NewSkill> = Vec::new();
    let mut names = HashMap::new();
    let mut skills = distinct(skills);
    // Some may only have a name, so there's room for more than come over...
    let more = skills.len().saturating_sub(MAX_SKILLS * 2);
    skills.truncate(MAX_SKILLS * 2);

    if more > 0 {
        left_out.push(format!(
            "{more} of its skills, because a bot can bring up to {MAX_SKILLS}."
        ));
    }

    for skill in skills {
        let said = cleaner.line(&skill.name, "the name of a skill", MAX_QUOTE);
        let place = format!("the skill “{said}”");
        let steps = cleaner.clean(&skill.steps, &place);
        let description = cleaner.line(
            &skill.description,
            &format!("the description of the skill “{said}”"),
            MAX_DESCRIPTION,
        );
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

        if !skill.unknown.is_empty() {
            let fields = listed(skill.unknown, cleaner, &place);
            left_out.push(format!("What Nanocrew doesn’t know of the skill “{said}”: {fields}."));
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
            to_do: skill
                .to_do
                .iter()
                .map(|task| cleaner.line(task, &place, MAX_LINE))
                .collect(),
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
    let mut routines = distinct(routines);
    let more = routines.len().saturating_sub(MAX_ROUTINES * 2);
    routines.truncate(MAX_ROUTINES * 2);

    if more > 0 {
        left_out.push(format!(
            "{more} of its routines, because a nano can have up to {MAX_ROUTINES}."
        ));
    }

    for routine in routines {
        let said = cleaner.line(&routine.name, "the name of a routine", MAX_ROUTINE_NAME);
        let place = format!("the routine “{said}”");
        let instruction = cleaner.clean(&routine.instruction, &place);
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

        if !routine.unknown.is_empty() {
            let fields = listed(routine.unknown, cleaner, &place);
            left_out.push(format!("What Nanocrew doesn’t know of the routine “{said}”: {fields}."));
        }

        let about = format!("what starts the routine “{said}”");
        let timezone = match routine.starts.iter().any(|start| start.timezone.is_empty()) {
            true => cleaner.line(&routine.timezone, &about, MAX_NAME),
            false => String::new(),
        };
        let all = distinct(routine.starts);
        let more_starts = all.len().saturating_sub(MAX_STARTS);
        let all: Vec<raw::Start> = all
            .iter()
            .take(MAX_STARTS)
            .map(|start| raw::Start {
                cron: cleaner.line(&start.cron, &about, MAX_QUOTE),
                said: cleaner.line(&start.said, &about, MAX_QUOTE),
                timezone: if start.timezone.is_empty() {
                    timezone.clone()
                } else {
                    cleaner.line(&start.timezone, &about, MAX_NAME)
                },
                details: cleaner.line(&start.details, &about, MAX_QUOTE),
                minutes: start.minutes,
                when: start.when.clone(),
                events: start.events.clone(),
                trigger: cleaner.line(&start.trigger, &about, MAX_NAME),
            })
            .collect();
        let mut starts = schedules::read(&distinct(all), zone, now);

        if more_starts > 0 {
            starts.to_do.push(format!("{more_starts} more things started it."));
        }

        let mut used = Vec::new();
        let mut missing = Vec::new();

        for skill in distinct(routine.skills) {
            let skill = line(&cleaner.clean(&skill, &place), MAX_QUOTE);

            match names.get(&skill) {
                Some(name) => used.push(name.clone()),
                None => missing.push(skill),
            }
        }

        if !missing.is_empty() {
            let skills = listed(missing, cleaner, &place);
            starts
                .to_do
                .push(format!("It used skills that don’t come over: {skills}."));
        }

        let words: Vec<String> = distinct(routine.only_when)
            .iter()
            .map(|words| cleaner.line(words, &about, MAX_QUOTE))
            .collect();
        // Without them, more could start it than before...
        let only_when = Words::read(&words).unwrap_or_else(|_| {
            starts
                .to_do
                .push("Set what its events have to contain. What the import says can’t be used.".to_owned());

            Words::default()
        });

        found.push(NewRoutine {
            id: format!("{id}.r{}", found.len()),
            name: if said.is_empty() { "Unnamed".to_owned() } else { said },
            instruction,
            when: starts.when,
            webhook: starts.webhook,
            github: starts.github,
            only_when: only_when.0,
            skills: distinct(used),
            to_do: starts.to_do,
        });
    }

    found
}

/// The groups, with their members by the IDs they get here.
fn place(groups: &[raw::Group], bots: &[raw::Bot], cleaner: &mut Cleaner) -> Vec<NewGroup> {
    let mut by_id = HashMap::new();
    let mut by_name = HashMap::new();

    for (index, bot) in bots.iter().enumerate() {
        if !bot.id.is_empty() {
            by_id.entry(bot.id.as_str()).or_insert(index);
        }

        by_name.entry(bot.name.to_lowercase()).or_insert(index);
    }

    groups
        .iter()
        .enumerate()
        .map(|(index, group)| {
            let mut members = Vec::new();
            let mut missing = HashSet::new();

            for member in &group.members {
                let bot = by_id
                    .get(member.as_str())
                    .or_else(|| by_name.get(&member.to_lowercase()));

                match bot {
                    Some(bot) => members.push(format!("b{bot}")),
                    None => {
                        missing.insert(member);
                    }
                }
            }

            let name = cleaner.line(&group.name, "the name of a group", MAX_NAME);

            NewGroup {
                id: format!("g{index}"),
                name: if name.is_empty() { "Unnamed".to_owned() } else { name },
                members: distinct(members),
                missing: missing.len(),
            }
        })
        .collect()
}

/// Each app once, with where it is if that's an address on the internet.
fn apps(apps: Vec<(String, String)>, cleaner: &mut Cleaner, left_out: &mut Vec<String>) -> Vec<String> {
    let mut apps = distinct(apps);
    let more = apps.len().saturating_sub(MAX_LINES);
    apps.truncate(MAX_LINES);

    if more > 0 {
        left_out.push(format!("The names of {more} more apps."));
    }

    let named = apps.iter().map(|(name, address)| {
        let name = cleaner.line(name, "the name of an app", MAX_NAME);
        // Anything else in the address may be a key...
        let host = url::Url::parse(address)
            .ok()
            .and_then(|url| url.host_str().map(str::to_owned))
            .map(|host| cleaner.clean(&host, "the address of an app"));

        match host {
            Some(host) if name.is_empty() => host,
            Some(host) => format!("{name} ({host})"),
            None => name,
        }
    });

    distinct(named.filter(|app| !app.is_empty()).collect())
}

/// A few names, and how many more there are.
fn listed(names: Vec<String>, cleaner: &mut Cleaner, place: &str) -> String {
    let names = distinct(names);
    let shown: Vec<String> = names
        .iter()
        .take(MAX_NAMED)
        .map(|name| line(&cleaner.clean(name, place), MAX_NAME))
        .collect();
    let shown = shown.join(", ");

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
