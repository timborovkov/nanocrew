//! What an export says, before any of it is checked.

#[derive(Default)]
pub struct Bot {
    pub id: String,
    pub name: String,
    pub title: String,
    pub description: String,
    pub instructions: String,
    pub memories: Vec<String>,
    pub skills: Vec<Skill>,
    pub routines: Vec<Routine>,
    /// The name and address of each app it was connected to.
    pub apps: Vec<(String, String)>,
    pub files: Vec<String>,
}

#[derive(Clone, Default, PartialEq)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub steps: String,
}

#[derive(Clone, Default, PartialEq)]
pub struct Routine {
    pub name: String,
    pub instruction: String,
    /// What starts it, in one word.
    pub trigger: String,
    pub cron: String,
    /// When it runs, in words.
    pub said: String,
    pub timezone: String,
    pub skills: Vec<String>,
    /// What else there is to know about what starts it.
    pub details: String,
}

#[derive(Default)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub members: Vec<String>,
}

impl Bot {
    /// Whether two of them are parts of one, because it was too long for one file.
    pub fn is_part_of(&self, other: &Self) -> bool {
        !self.id.is_empty() && self.id == other.id && self.name.to_lowercase() == other.name.to_lowercase()
    }

    pub fn add(&mut self, part: Self) {
        for (mine, more) in [
            (&mut self.instructions, part.instructions),
            (&mut self.description, part.description),
        ] {
            if mine.contains(&more) {
                continue;
            }

            if more.contains(mine.as_str()) {
                *mine = more;
            } else {
                mine.push_str("\n\n");
                mine.push_str(&more);
            }
        }

        if self.title.is_empty() {
            self.title = part.title;
        }

        self.memories.extend(part.memories);
        self.skills.extend(part.skills);
        self.routines.extend(part.routines);
        self.apps.extend(part.apps);
        self.files.extend(part.files);
    }
}
