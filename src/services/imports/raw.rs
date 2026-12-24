//! What an export says, before any of it is checked.

#[derive(Default)]
pub struct Bot {
    pub id: String,
    pub name: String,
    pub title: String,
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

#[derive(Clone, Default, Eq, Hash, PartialEq)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub steps: String,
    pub unknown: Vec<String>,
}

#[derive(Clone, Default, Eq, Hash, PartialEq)]
pub struct Routine {
    pub name: String,
    pub instruction: String,
    /// Everything that starts it.
    pub starts: Vec<Start>,
    pub skills: Vec<String>,
    pub unknown: Vec<String>,
}

#[derive(Clone, Default, Eq, Hash, PartialEq)]
pub struct Start {
    /// In one word.
    pub trigger: String,
    pub cron: String,
    /// How many minutes apart it runs, if that's how it's set.
    pub minutes: Option<u32>,
    /// When it runs, in words.
    pub said: String,
    pub timezone: String,
    /// What else there is to know about it.
    pub details: String,
}

#[derive(Default)]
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
