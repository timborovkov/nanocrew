//! A nano as one file, which someone saves and gives to somebody else. `docs/nano-files.md` describes it.
//!
//! What goes in is what [`NanoFile`] has a field for, and nothing else, so nothing about an install or a person
//! gets in because someone forgot to take it out. Coming back, it's a stranger's file like any other here.

use std::cmp::Reverse;
use std::collections::HashSet;
use std::sync::LazyLock;
use std::time::Instant;

use regex::{Captures, Regex};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::documents::{Count, MAX_BYTES, MAX_VALUES, NO_ROOM, decode};
use super::raw::{Bot, Routine, Skill, Start};
use super::secrets::LEFT_OUT;
use super::{
    Cleaner, File, Look, MAX_INTRODUCTION, MAX_MEMORIES, MAX_NAME, MAX_NAMED, MAX_QUOTE, MAX_ROLE, MAX_ROUTINE_NAME,
    MAX_TIME, NewBot, NewMemory, NewRoutine, NewSkill, Skipped, TOO_SLOW, line, note,
};
use crate::actions::skills::MAX_DESCRIPTION;
use crate::models::{GithubEvent, Kind, When};
use crate::services::approvals::Site;

const FORMAT: &str = "nanocrew-nano";
/// Goes up when an older Nanocrew would read a file wrong. A new field alone doesn't need that, because it says
/// which fields it doesn't know.
const VERSION: u64 = 1;

const NEWER: &str = "It was made by a newer version of Nanocrew. Update this one first.";
const NOT_ONE: &str = "It isn’t a nano’s file. Choose the one that ends in .nano.json.";
const BROKEN: &str = "It’s broken, or someone changed it in a way Nanocrew can’t read.";

/// What a file has that this version doesn't know. It's only ever read, to say what it was.
type Unknown = Map<String, Value>;

/// Everything there can be in a file. Think of who will read it before you add a field.
#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct NanoFile {
    pub name: String,
    pub role: String,
    pub introduction: String,
    pub instructions: String,
    pub look: FileLook,
    pub skills: Vec<FileSkill>,
    pub routines: Vec<FileRoutine>,
    pub memories: Vec<String>,
    #[serde(flatten, skip_serializing)]
    pub unknown: Unknown,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct FileLook {
    pub color: String,
    pub pattern: u32,
    /// One of `PICTURES`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub character: Option<String>,
    #[serde(flatten, skip_serializing)]
    pub unknown: Unknown,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct FileSkill {
    pub name: String,
    pub description: String,
    pub steps: String,
    /// The names of files it needs, which stay behind.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files_left_out: Vec<String>,
    #[serde(flatten, skip_serializing)]
    pub unknown: Unknown,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct FileRoutine {
    pub name: String,
    pub instruction: String,
    /// Each a [`When`], without what it leaves empty.
    pub schedules: Vec<Value>,
    /// Whose clock those go by, if they go by one.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub timezone: String,
    /// Whether it has one. Its address and key stay behind.
    #[serde(skip_serializing_if = "is_off")]
    pub webhook: bool,
    /// Each a [`GithubEvent`], or one that only a newer Nanocrew knows.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub github: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub only_when: Vec<String>,
    #[serde(flatten, skip_serializing)]
    pub unknown: Unknown,
}

/// What's around it, with the most telling part first.
#[derive(Serialize)]
struct Document<'a> {
    format: &'static str,
    version: u64,
    nano: &'a NanoFile,
}

fn is_off(on: &bool) -> bool {
    !on
}

/// A nano that's ready to go in a file.
pub struct Cleaned {
    pub nano: NanoFile,
    /// What looked like a key and the like, and where.
    pub secrets: Vec<String>,
    pub had_hidden: bool,
}

impl NanoFile {
    /// Take out what looks like a key, what nobody can see, and every address of this install, in all texts.
    pub fn clean(mut self, own: &HashSet<Site>) -> Result<Cleaned, &'static str> {
        let own = Own::new(own);
        let mut cleaner = Cleaner::new(Instant::now() + MAX_TIME);
        let mut text = |text: &mut String, place: &str, limit: Option<usize>| {
            // First, because a character nobody can see could hide an address...
            let clean = cleaner.clean(text, place);
            let without = own.taken_out_of(&clean);

            if without != clean {
                note(&mut cleaner.secrets, &format!("an address of this Nanocrew in {place}"));
            }

            *text = match limit {
                Some(limit) => line(&without, limit),
                None => without,
            };
        };

        text(&mut self.name, "its name", Some(MAX_NAME));
        text(&mut self.role, "its role", Some(MAX_ROLE));
        text(&mut self.introduction, INTRODUCTION, Some(MAX_INTRODUCTION));
        text(&mut self.instructions, "its instructions", None);

        for skill in &mut self.skills {
            text(&mut skill.name, "the name of a skill", Some(MAX_QUOTE));
            let place = format!("the skill “{}”", skill.name);
            text(&mut skill.description, &place, Some(MAX_DESCRIPTION));
            text(&mut skill.steps, &place, None);

            for file in &mut skill.files_left_out {
                text(file, &place, Some(MAX_QUOTE));
            }
        }

        for routine in &mut self.routines {
            text(&mut routine.name, "the name of a routine", Some(MAX_ROUTINE_NAME));
            let place = format!("the routine “{}”", routine.name);
            text(&mut routine.instruction, &place, None);

            for words in &mut routine.only_when {
                text(words, &place, Some(MAX_QUOTE));
            }
        }

        for memory in &mut self.memories {
            text(memory, "its memory", None);
        }

        if cleaner.is_late {
            return Err("There’s too much in this nano for one file. Turn off skills it doesn’t need.");
        }

        Ok(Cleaned {
            nano: self,
            secrets: cleaner.secrets,
            had_hidden: cleaner.had_hidden,
        })
    }

    /// Only the parts with these IDs, and always the profile.
    pub fn only(mut self, chosen: &HashSet<&str>) -> Self {
        self.skills = keep(self.skills, "s", chosen);
        self.routines = keep(self.routines, "r", chosen);
        self.memories = keep(self.memories, "m", chosen);

        self
    }

    /// The file itself, or why it can't be one that this version reads back.
    pub fn write(&self) -> Result<String, &'static str> {
        if self.memories.len() > MAX_MEMORIES {
            return Err("A file has room for 300 memories. Untick some.");
        }

        let document = Document {
            format: FORMAT,
            version: VERSION,
            nano: self,
        };
        let text = serde_json::to_string_pretty(&document).map_err(|_| BROKEN)? + "\n";

        if text.len() > MAX_BYTES {
            return Err("A file can have up to 4 MB. Untick some skills.");
        }

        Ok(text)
    }

    /// The same as an import shows it, for a page to pick from. Each part has an ID for [`Self::only`].
    pub fn shown(&self, left_out: Vec<String>, secrets: Vec<String>) -> NewBot {
        let routine = |(index, routine): (usize, &FileRoutine)| NewRoutine {
            id: format!("r{index}"),
            name: routine.name.clone(),
            instruction: routine.instruction.clone(),
            when: routine
                .schedules
                .iter()
                .filter_map(|when| When::deserialize(when).ok())
                .collect(),
            webhook: routine.webhook,
            github: routine
                .github
                .iter()
                .filter_map(|event| GithubEvent::named(event))
                .collect(),
            only_when: routine.only_when.clone(),
            skills: Vec::new(),
            to_do: (!routine.timezone.is_empty())
                .then(|| format!("Its times are for {}.", routine.timezone))
                .into_iter()
                .collect(),
        };
        let skill = |(index, skill): (usize, &FileSkill)| NewSkill {
            id: format!("s{index}"),
            name: skill.name.clone(),
            description: skill.description.clone(),
            steps: skill.steps.clone(),
            to_do: Vec::new(),
        };
        let memory = |(index, text): (usize, &String)| NewMemory {
            id: format!("m{index}"),
            text: text.clone(),
        };

        NewBot {
            id: "nano".to_owned(),
            name: self.name.clone(),
            role: self.role.clone(),
            introduction: self.introduction.clone(),
            job: self.instructions.clone(),
            look: Look::read(&self.look),
            memories: self.memories.iter().enumerate().map(memory).collect(),
            skills: self.skills.iter().enumerate().map(skill).collect(),
            routines: self.routines.iter().enumerate().map(routine).collect(),
            to_do: Vec::new(),
            left_out,
            secrets,
        }
    }
}

pub const INTRODUCTION: &str = "how other nanos see it";

fn keep<T>(parts: Vec<T>, kind: &str, chosen: &HashSet<&str>) -> Vec<T> {
    parts
        .into_iter()
        .enumerate()
        .filter(|(index, _)| chosen.contains(format!("{kind}{index}").as_str()))
        .map(|(_, part)| part)
        .collect()
}

/// A schedule as it's written in a file.
pub fn schedule(when: &When) -> Value {
    let mut written = json!(when);

    if let Value::Object(fields) = &mut written {
        fields.retain(|_, value| !value.is_null());
    }

    written
}

/// The addresses that lead here, however a text writes them.
struct Own<'a> {
    sites: &'a HashSet<Site>,
    pattern: Option<Regex>,
}

impl<'a> Own<'a> {
    fn new(sites: &'a HashSet<Site>) -> Self {
        let mut hosts: Vec<&str> = sites.iter().map(Site::host).collect();
        // The first that fits counts, and one could begin with another...
        hosts.sort_by_key(|host| (Reverse(host.len()), *host));
        hosts.dedup();
        let hosts = hosts.into_iter().map(regex::escape).collect::<Vec<_>>().join("|");
        let end = r#"\s"'<>()\[\]{}`|“”‘’«»"#;

        Self {
            sites,
            pattern: (!hosts.is_empty()).then(|| {
                Regex::new(&format!(
                    r"(?xi)
                    (?<before> ^ | [^a-z0-9.\-] )
                    (?<start> (?: [a-z][a-z0-9+.\-]*:// )? (?: [\w.+%:~\-]+@ )? )
                    (?<host> {hosts} )
                    (?<longer> \.?-?[a-z0-9][a-z0-9.\-]* )?
                    (?: \.?:(?<port> \d+ ) )?
                    (?<path> \.?(?: [/?\#][^{end}]*[^{end}.,;:!?*_] | / ) )?"
                ))
                .expect("a pattern")
            }),
        }
    }

    fn is_meant(&self, found: &Captures) -> bool {
        let has = |part: &str| found.name(part).is_some_and(|part| !part.is_empty());
        let host = &found["host"];

        // Another one that only begins the same...
        if has("longer") {
            return false;
        }

        // A single word may not be one, such as "localhost" in a sentence or a folder's name...
        if !host.contains(['.', ':']) && !has("start") {
            let is_in_path = ["/", "\\", "_"].contains(&&found["before"]);

            if is_in_path || !(has("port") || has("path")) {
                return false;
            }
        }

        let port = match found.name("port").map(|port| port.as_str()) {
            None | Some("80" | "443") => String::new(),
            Some(port) => format!(":{port}"),
        };

        Site::of(&format!("http://{host}{port}")).is_some_and(|site| self.sites.contains(&site))
    }

    /// A text without them. Whoever has the address of a webhook also needs its key, but the part that can't be
    /// guessed is nobody else's business, wherever it was.
    fn taken_out_of(&self, text: &str) -> String {
        static DOOR: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"(?i)(?:https?://)?[\w.:\[\]@%/-]*/api/(?:webhooks|github)/[a-z0-9]{32}").expect("a pattern")
        });

        let text = DOOR.replace_all(text, LEFT_OUT);

        match &self.pattern {
            Some(pattern) => pattern
                .replace_all(&text, |found: &Captures| match self.is_meant(found) {
                    true => format!("{}{LEFT_OUT}", &found["before"]),
                    false => found[0].to_owned(),
                })
                .into_owned(),
            None => text.into_owned(),
        }
    }
}

/// Every nano in some files, one in each, and the files that hold none.
pub fn read(files: &[File], until: Instant) -> Result<(Vec<Bot>, Vec<Skipped>), &'static str> {
    let (mut bots, mut skipped) = (Vec::new(), Vec::new());
    let (mut room, mut values) = (MAX_BYTES, 0);

    for file in files {
        room = room.checked_sub(file.bytes.len()).ok_or(NO_ROOM)?;

        if Instant::now() > until {
            return Err(TOO_SLOW);
        }

        match read_one(&file.bytes, &mut values) {
            Ok(bot) => bots.push(bot),
            Err(NO_ROOM) => return Err(NO_ROOM),
            Err(reason) => skipped.push(Skipped {
                name: file.name.clone(),
                reason,
            }),
        }
    }

    Ok((bots, skipped))
}

fn read_one(bytes: &[u8], values: &mut usize) -> Result<Bot, &'static str> {
    let text = decode(bytes).ok_or(NOT_ONE)?;
    // Each takes far more memory than it has text, so they're counted before any is kept...
    let Count(count) = serde_json::from_str(&text).map_err(|_| match text.contains(FORMAT) {
        true => BROKEN,
        false => NOT_ONE,
    })?;
    *values += count;

    if *values > MAX_VALUES {
        return Err(NO_ROOM);
    }

    let Ok(Value::Object(mut file)) = serde_json::from_str(&text) else {
        return Err(NOT_ONE);
    };

    if file.remove("format").is_none_or(|format| format != FORMAT) {
        return Err(NOT_ONE);
    }

    match file.remove("version") {
        Some(version) if version.as_u64() == Some(VERSION) => {}
        Some(version) if version.as_f64().is_some_and(|version| version > VERSION as f64) => return Err(NEWER),
        _ => return Err(BROKEN),
    }

    let nano = file.remove("nano").ok_or(BROKEN)?;
    let nano: NanoFile = serde_json::from_value(nano).map_err(|_| BROKEN)?;

    Ok(bot(nano, file))
}

fn bot(nano: NanoFile, beside: Unknown) -> Bot {
    let names = |unknown: Unknown| unknown.into_iter().map(|(name, _)| name);
    let look = Look::read(&nano.look);

    Bot {
        name: nano.name,
        title: nano.role,
        introduction: nano.introduction,
        instructions: vec![nano.instructions],
        memories: nano.memories,
        skills: nano
            .skills
            .into_iter()
            .map(|skill| Skill {
                name: skill.name,
                description: skill.description,
                steps: skill.steps,
                to_do: (!skill.files_left_out.is_empty())
                    .then(|| {
                        format!(
                            "Check that its steps work without its files, which didn’t come along: {}.",
                            named(&skill.files_left_out)
                        )
                    })
                    .into_iter()
                    .collect(),
                unknown: names(skill.unknown).collect(),
            })
            .collect(),
        routines: nano.routines.into_iter().map(routine).collect(),
        left_out: look
            .is_none()
            .then(|| "Its look, because Nanocrew doesn’t know it. It gets another one.".to_owned())
            .into_iter()
            .collect(),
        look,
        unknown: names(beside)
            .chain(names(nano.unknown))
            .chain(names(nano.look.unknown))
            .collect(),
        ..Bot::default()
    }
}

/// The first few names, and how many more there are.
fn named(names: &[String]) -> String {
    let shown = names.iter().take(MAX_NAMED).cloned().collect::<Vec<_>>().join(", ");

    match names.len().saturating_sub(MAX_NAMED) {
        0 => shown,
        more => format!("{shown} and {more} more"),
    }
}

fn routine(routine: FileRoutine) -> Routine {
    let on = |trigger: &str, details: String| Start {
        trigger: trigger.to_owned(),
        details,
        ..Start::default()
    };
    let mut starts: Vec<Start> = routine.schedules.iter().map(start).collect();

    if routine.webhook {
        starts.push(on("webhook", String::new()));
    }

    if !routine.github.is_empty() {
        let known = routine.github.iter().filter_map(|event| GithubEvent::named(event));

        starts.push(Start {
            events: Some(known.collect()),
            ..on("github", routine.github.join(", "))
        });
    }

    // Its owner started it by hand, so nothing is missing...
    if starts.is_empty() {
        starts.push(on("manual", String::new()));
    }

    Routine {
        name: routine.name,
        instruction: routine.instruction,
        starts,
        timezone: routine.timezone,
        only_when: routine.only_when,
        unknown: routine.unknown.into_iter().map(|(name, _)| name).collect(),
        ..Routine::default()
    }
}

fn start(written: &Value) -> Start {
    let fields = written.as_object();
    // What it says is at least there to read if it can't be used, such as a time that has passed...
    let said: Vec<String> = fields
        .into_iter()
        .flatten()
        .map(|(name, value)| match value {
            Value::String(value) => format!("{name}: {value}"),
            value => format!("{name}: {value}"),
        })
        .collect();

    Start {
        // One that counts from now would be another time for whoever looked at it a minute ago...
        when: When::deserialize(written)
            .ok()
            .filter(|when| when.kind != Kind::Manual && when.in_minutes.is_none())
            // Something it doesn't know could change when it runs...
            .filter(|when| {
                let known = schedule(when);

                fields
                    .into_iter()
                    .flatten()
                    .all(|(name, value)| value.is_null() || known.get(name).is_some())
            }),
        said: match fields {
            Some(_) => said.join(", "),
            None => written.to_string(),
        },
        ..Start::default()
    }
}
