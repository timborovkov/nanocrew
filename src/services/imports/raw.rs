//! What an export says, before any of it is checked.

use std::io::{Error, Write};

use serde::Serialize;

use super::Look;
use crate::models::{GithubEvent, When};

#[derive(Default, Serialize)]
pub struct Bot {
    pub id: String,
    pub name: String,
    pub title: String,
    /// What other nanos hear about it.
    pub introduction: String,
    pub look: Option<Look>,
    /// In parts, if there are more of them.
    pub descriptions: Vec<String>,
    pub instructions: Vec<String>,
    pub memories: Vec<String>,
    pub skills: Vec<Skill>,
    pub routines: Vec<Routine>,
    /// The name and address of each app it was connected to.
    pub apps: Vec<(String, String)>,
    pub files: Vec<String>,
    /// The names of fields that nothing here reads.
    pub unknown: Vec<String>,
    /// What to say about it besides, in our own words.
    pub to_do: Vec<String>,
    pub left_out: Vec<String>,
}

#[derive(Clone, Default, Eq, Hash, PartialEq, Serialize)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub steps: String,
    /// What to say about it besides, in our own words.
    pub to_do: Vec<String>,
    pub unknown: Vec<String>,
}

#[derive(Clone, Default, Eq, Hash, PartialEq, Serialize)]
pub struct Routine {
    pub name: String,
    pub instruction: String,
    /// Everything that starts it.
    pub starts: Vec<Start>,
    /// For what starts it without saying one. Never copied into each, because there can be thousands.
    pub timezone: String,
    pub skills: Vec<String>,
    /// What an event has to hold one of to start it.
    pub only_when: Vec<String>,
    pub unknown: Vec<String>,
}

#[derive(Clone, Default, Eq, Hash, PartialEq, Serialize)]
pub struct Start {
    /// In one word.
    pub trigger: String,
    pub cron: String,
    /// How many minutes apart it runs, if that's how it's set.
    pub minutes: Option<u32>,
    /// The schedule itself, if it's from Nanocrew.
    pub when: Option<When>,
    /// What on GitHub starts it, if that's from Nanocrew. Only what this version knows.
    pub events: Option<Vec<GithubEvent>>,
    /// When it runs, in words.
    pub said: String,
    pub timezone: String,
    /// What else there is to know about it.
    pub details: String,
}

#[derive(Default, Serialize)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub members: Vec<String>,
    pub unknown: Vec<String>,
}

impl Bot {
    /// The same for all parts of one, because it was too long for one file.
    pub fn whole(&self) -> Option<(String, String)> {
        (!self.id.is_empty()).then(|| (self.id.clone(), self.name.to_lowercase()))
    }

    pub fn add(&mut self, part: Self) {
        if self.title.is_empty() {
            self.title = part.title;
        } else if self.title != part.title {
            self.descriptions.push(part.title);
        }

        self.descriptions.extend(part.descriptions);
        self.instructions.extend(part.instructions);
        self.memories.extend(part.memories);
        self.skills.extend(part.skills);
        self.routines.extend(part.routines);
        self.apps.extend(part.apps);
        self.files.extend(part.files);
        self.unknown.extend(part.unknown);
        self.to_do.extend(part.to_do);
        self.left_out.extend(part.left_out);
    }
}

/// How much more text there may be. A small file could turn into a very large one if anything in it is repeated,
/// so all that's read and all that comes out has to fit.
pub struct Room(pub usize);

impl Room {
    /// Whether there's still room for this too.
    pub fn takes(&mut self, value: &impl Serialize) -> bool {
        serde_json::to_writer(&mut *self, value).is_ok()
    }
}

impl Write for Room {
    fn write(&mut self, bytes: &[u8]) -> Result<usize, Error> {
        self.0 = self.0.checked_sub(bytes.len()).ok_or_else(|| Error::other("full"))?;

        Ok(bytes.len())
    }

    fn flush(&mut self) -> Result<(), Error> {
        Ok(())
    }
}
