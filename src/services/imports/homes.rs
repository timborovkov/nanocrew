//! Reads the folders OpenClaw and Hermes keep their agents in, or a backup of one. Only files we know are
//! opened. Those with settings and keys never are.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::LazyLock;
use std::time::Instant;

use serde_json::Value;
use sha2::{Digest, Sha256};

use super::documents::{MAX_BYTES, decode};
use super::raw::{Bot, Routine, Skill, Start};
use super::{File, MAX_BOTS, Skipped, Source, TOO_MANY};
use crate::actions::skill_imports::read_manifest;
use crate::services::tarball;
use crate::services::zip::{Zip, is_zip};

/// Notes of single days, of which an older one rarely matters. The page has the same limit.
const MAX_DAYS: usize = 30;
const MAX_SKILLS: usize = 400;

/// How much text all agents can have together. What they share counts for each of them.
const MAX_TOTAL: usize = 12_000_000;
const MAX_PATH: usize = 1_000;
const MAX_DEPTH: usize = 40;

const NO_ROOM: &str = "There’s more than 4 MB of text in this. Choose the folder of one agent at a time instead.";
const TOO_MUCH: &str =
    "The skills these agents share are too much for all of them. Choose the folder of one agent at a time instead.";
const EMPTY: &str = "It’s empty, so the command didn’t work. OpenClaw has to be running for it.";
const UNKNOWN: &str = "It isn’t a file Nanocrew looks for.";
const NOT_TEXT: &str = "It isn’t text.";
const NOT_JSON: &str = "It’s broken, so its routines stay behind.";
const NO_BOT: &str = "The bot it’s for isn’t in this.";

/// Files the app itself goes by, so nothing here does. They're never opened.
const RUNTIME: [&str; 3] = ["TOOLS.md", "HEARTBEAT.md", "BOOT.md"];

/// The files OpenClaw starts every agent with, one name and the start of a SHA-256 on each line. Made from the
/// templates in every published version. One that's still the same says nothing about its owner.
static TEMPLATES: LazyLock<HashSet<&str>> = LazyLock::new(|| include_str!("openclaw-templates.txt").lines().collect());

/// How Hermes starts out, before anyone changes it.
const HERMES_SOULS: [&str; 2] = [
    "You are Hermes Agent, an intelligent AI assistant created by Nous Research.",
    "# Hermes Agent Persona <!-- This file defines the agent's personality and tone.",
];
const HERMES_ENDS: [&str; 2] = [
    "Be targeted and efficient in your exploration and investigations.",
    "to use the default personality. -->",
];

/// Paths and what's in them, from one archive or from files chosen one by one.
type Files = BTreeMap<String, String>;

pub fn read(files: &[File], from: Source, until: Instant) -> Result<(Vec<Bot>, Vec<Skipped>), &'static str> {
    let mut bots = Vec::new();
    let mut skipped = Vec::new();
    let mut room = MAX_BYTES;
    let mut left = MAX_TOTAL;
    let (packed, loose): (Vec<_>, Vec<_>) = files
        .iter()
        .partition(|file| is_zip(&file.bytes) || tarball::is_gzip(&file.bytes));
    let mut all = packed
        .into_iter()
        .map(|file| Folder::open(&file.bytes, until))
        .collect::<Result<Vec<_>, _>>()?;

    if !loose.is_empty() {
        all.push(Folder::Loose(loose));
    }

    for folder in all {
        let paths = folder.paths(until)?;
        let homes = Homes::find(&paths, from)?;

        if bots.len() + homes.agents.len() > MAX_BOTS {
            return Err(TOO_MANY);
        }

        // Which skills came with Hermes comes first, because those would take up all the room...
        let lists = homes.agents.iter().map(Agent::built_in).collect();
        let mut files = texts(folder.read(&lists, &mut room, &mut skipped, until)?, &mut skipped);
        let mut wanted = homes.wanted(&paths, &files);
        wanted.retain(|path| !files.contains_key(path));
        files.extend(texts(
            folder.read(&wanted, &mut room, &mut skipped, until)?,
            &mut skipped,
        ));

        if let Folder::Loose(loose) = &folder {
            let unknown = loose
                .iter()
                .filter(|file| !wanted.contains(&file.name) && !files.contains_key(&file.name));

            skipped.extend(unknown.map(|file| Skipped {
                name: file.name.clone(),
                reason: UNKNOWN,
            }));
        }

        let mut found = Vec::new();

        for agent in &homes.agents {
            found.push(match from {
                Source::Hermes => hermes(agent, &paths, &files, &mut left, &mut skipped)?,
                _ => openclaw(agent, &paths, &files, &mut left)?,
            });
        }

        if from != Source::Hermes {
            give_jobs(&homes, &files, &mut found, &mut skipped);
        }

        bots.extend(found);
    }

    Ok((bots, skipped))
}

/// Where the files of an import are.
enum Folder<'a> {
    Zip(Zip<'a>),
    Tarball(&'a [u8]),
    Loose(Vec<&'a File>),
}

impl<'a> Folder<'a> {
    fn open(bytes: &'a [u8], until: Instant) -> Result<Self, &'static str> {
        if is_zip(bytes) {
            return Ok(Self::Zip(Zip::open(bytes)?));
        }

        tarball::paths(bytes, until).map(|_| Self::Tarball(bytes))
    }

    /// All paths that a real one could have. Going through very long ones would take too long.
    fn paths(&self, until: Instant) -> Result<Vec<String>, &'static str> {
        let mut paths = match self {
            Self::Zip(zip) => zip.entries().iter().map(|entry| plain_path(&entry.path)).collect(),
            Self::Tarball(bytes) => tarball::paths(bytes, until)?,
            Self::Loose(files) => files.iter().map(|file| file.name.clone()).collect(),
        };
        paths.retain(|path| path.len() <= MAX_PATH && path.matches('/').count() <= MAX_DEPTH);

        Ok(paths)
    }

    fn read(
        &self,
        wanted: &HashSet<String>,
        room: &mut usize,
        skipped: &mut Vec<Skipped>,
        until: Instant,
    ) -> Result<Vec<(String, Vec<u8>)>, &'static str> {
        let mut read = Vec::new();

        match self {
            _ if wanted.is_empty() => {}
            Self::Tarball(bytes) => read = tarball::read(bytes, wanted, room, until)?.ok_or(NO_ROOM)?,
            Self::Zip(zip) => {
                for entry in zip.entries() {
                    let name = plain_path(&entry.path);

                    if !wanted.contains(&name) {
                        continue;
                    }

                    match zip.read(entry, room) {
                        Ok(contents) => read.push((name, contents)),
                        Err(_) if *room == 0 => return Err(NO_ROOM),
                        Err(reason) => skipped.push(Skipped { name, reason }),
                    }
                }
            }
            Self::Loose(files) => {
                for file in files.iter().filter(|file| wanted.contains(&file.name)) {
                    *room = room.checked_sub(file.bytes.len()).ok_or(NO_ROOM)?;
                    read.push((file.name.clone(), file.bytes.clone()));
                }
            }
        }

        Ok(read)
    }
}

fn plain_path(path: &str) -> String {
    path.strip_prefix("./").unwrap_or(path).to_owned()
}

fn texts(read: Vec<(String, Vec<u8>)>, skipped: &mut Vec<Skipped>) -> Files {
    let mut files = Files::new();

    for (name, bytes) in read {
        match decode(&bytes) {
            Some(text) => {
                files.insert(name, text.replace("\r\n", "\n"));
            }
            None => skipped.push(Skipped { name, reason: NOT_TEXT }),
        }
    }

    files
}

/// One agent's folder, by the start of all paths in it.
struct Agent {
    folder: String,
    /// The folder that has what all agents share.
    home: String,
    id: String,
}

impl Agent {
    /// The list of skills that came with Hermes.
    fn built_in(&self) -> String {
        format!("{}skills/.bundled_manifest", self.folder)
    }

    /// Whether it's the one OpenClaw starts with.
    fn is_main(&self) -> bool {
        ["", "main"].contains(&self.id.as_str())
    }
}

struct Homes {
    agents: Vec<Agent>,
    from: Source,
}

impl Homes {
    /// The folders that have an agent's own files right in them.
    fn find(paths: &[String], from: Source) -> Result<Self, &'static str> {
        let marks: &[&str] = match from {
            Source::Hermes => &["SOUL.md", "memories/MEMORY.md", "memories/USER.md"],
            _ => &["SOUL.md", "IDENTITY.md", "MEMORY.md", "USER.md"],
        };
        let known: HashSet<&str> = paths.iter().map(String::as_str).collect();
        let mut folders: Vec<&str> = paths
            .iter()
            .filter_map(|path| marks.iter().find_map(|mark| path.strip_suffix(mark)))
            .filter(|folder| folder.is_empty() || folder.ends_with('/'))
            .filter(|folder| folder.split('/').all(may_have_agents))
            .collect();
        folders.sort_unstable_by_key(|folder| (folder.matches('/').count(), folder.trim_end_matches('/')));
        folders.dedup();

        let mut kept: HashSet<&str> = HashSet::new();
        let mut agents = Vec::new();

        for folder in folders {
            let above = ancestors(folder).find(|above| kept.contains(above));
            // What else is in an agent's folder is its own work, unless it's clearly another agent...
            let inside = above.map(|above| folder[above.len()..].trim_end_matches('/'));
            let is_agent = match (inside, from) {
                (None, _) => true,
                (Some(inside), Source::Hermes) => {
                    inside.strip_prefix("profiles/").is_some_and(|name| !name.contains('/'))
                }
                (Some(inside), _) => {
                    !inside.contains('/')
                        && ["SOUL.md", "AGENTS.md"]
                            .iter()
                            .all(|name| known.contains(format!("{folder}{name}").as_str()))
                }
            };

            if !is_agent {
                continue;
            }

            if agents.len() == MAX_BOTS {
                return Err(TOO_MANY);
            }

            kept.insert(folder);

            let name = folder.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
            let is_home = |start: &str| {
                let name = name.trim_start_matches('.').to_lowercase();

                name.is_empty() || name.starts_with(start)
            };
            let id = match from {
                Source::Hermes if inside.is_none() && is_home("hermes") => "",
                Source::Hermes => name,
                _ if name == "workspace" || is_home("openclaw") => "",
                _ => name.strip_prefix("workspace-").unwrap_or(name),
            };

            agents.push(Agent {
                folder: folder.to_owned(),
                home: ancestors(above.unwrap_or(folder)).next().unwrap_or_default().to_owned(),
                id: id.to_owned(),
            });
        }

        Ok(Self { agents, from })
    }

    /// Everything that's opened.
    fn wanted(&self, paths: &[String], files: &Files) -> HashSet<String> {
        let mut wanted = HashSet::new();

        for agent in &self.agents {
            let own = [
                "SOUL.md",
                "AGENTS.md",
                "IDENTITY.md",
                "USER.md",
                "MEMORY.md",
                "HERMES.md",
                ".hermes.md",
                "memories/USER.md",
                "memories/MEMORY.md",
                "cron/jobs.json",
            ];
            wanted.extend(own.iter().map(|name| format!("{}{name}", agent.folder)));

            let built_in = built_in(agent, files);
            let skills = skills(agent, self.from, paths).into_iter();
            wanted.extend(
                skills
                    .filter(|(folder, _)| !built_in.contains(&last(folder).to_lowercase()))
                    .take(MAX_SKILLS)
                    .map(|(_, path)| path.to_owned()),
            );

            // Hermes shares nothing between its profiles, and has no notes of days...
            if self.from != Source::Hermes {
                wanted.extend(days(agent, paths).into_iter().take(MAX_DAYS).cloned());
                wanted.extend(["automations.json", "cron/jobs.json"].map(|name| format!("{}{name}", agent.home)));
            }
        }

        wanted
    }
}

/// The last folder in a path.
fn last(folder: &str) -> &str {
    folder.trim_end_matches('/').rsplit('/').next().unwrap_or_default()
}

/// The names of the skills that came with Hermes.
fn built_in(agent: &Agent, files: &Files) -> HashSet<String> {
    files
        .get(&agent.built_in())
        .into_iter()
        .flat_map(|list| list.lines())
        .filter_map(|line| line.split(':').next())
        .map(|name| name.trim().to_lowercase())
        .collect()
}

fn may_have_agents(folder: &str) -> bool {
    // OpenClaw has a folder for each of its own profiles, such as `.openclaw-work`...
    let is_home = [".openclaw", ".hermes"].contains(&folder) || folder.starts_with(".openclaw-");
    let is_other = [
        "__MACOSX",
        "node_modules",
        "sandboxes",
        "sessions",
        "skills",
        "templates",
    ]
    .contains(&folder);

    (is_home || !folder.starts_with('.')) && !is_other
}

/// The folders a folder is in, from the closest one up.
fn ancestors(folder: &str) -> impl Iterator<Item = &str> {
    let mut rest = Some(folder.trim_end_matches('/')).filter(|folder| !folder.is_empty());

    std::iter::from_fn(move || {
        let inner = rest?;
        let above = inner.rfind('/').map_or("", |at| &inner[..=at]);
        rest = above.strip_suffix('/');

        Some(above)
    })
}

/// The notes of single days, newest first, after those that aren't about one day.
fn days<'a>(agent: &Agent, paths: &'a [String]) -> Vec<&'a String> {
    let start = format!("{}memory/", agent.folder);
    let mut days: Vec<(bool, &String)> = paths
        .iter()
        .filter_map(|path| {
            let name = path.strip_prefix(&start)?;

            (!name.contains('/') && name.ends_with(".md"))
                .then(|| (!name.starts_with(|char: char| char.is_ascii_digit()), path))
        })
        .collect();
    days.sort_unstable_by(|a, b| b.cmp(a));

    days.into_iter().map(|(_, path)| path).collect()
}

/// The folder and the path of each skill an agent can use.
fn skills<'a>(agent: &Agent, from: Source, paths: &'a [String]) -> Vec<(String, &'a str)> {
    let mut starts = vec![format!("{}skills/", agent.folder)];

    if from != Source::Hermes && agent.home != agent.folder {
        starts.push(format!("{}skills/", agent.home));
    }

    starts
        .iter()
        .flat_map(|start| {
            paths.iter().filter_map(move |path| {
                let folder = path.strip_prefix(start)?.strip_suffix("/SKILL.md")?;

                (!folder.split('/').any(|part| part.starts_with('.')))
                    .then(|| (format!("{start}{folder}/"), path.as_str()))
            })
        })
        .collect()
}

/// How many notes are in folders of their own, which stay behind. What OpenClaw dreams up itself doesn't count.
fn deeper_notes(agent: &Agent, paths: &[String]) -> usize {
    let start = format!("{}memory/", agent.folder);

    paths
        .iter()
        .filter_map(|path| path.strip_prefix(&start))
        .filter(|name| name.contains('/') && name.ends_with(".md") && !name.starts_with("dreaming/"))
        .count()
}

fn openclaw(agent: &Agent, paths: &[String], files: &Files, left: &mut usize) -> Result<Bot, &'static str> {
    let own = |name: &str| own(agent, files, name).filter(|text| !is_template(name, text));
    let (name, theme, rest) = own("IDENTITY.md").map(|text| identity(&text)).unwrap_or_default();
    let profile = last(&agent.home).strip_prefix(".openclaw-").unwrap_or_default();
    let mut bot = begin(match name.is_empty() {
        false => name,
        true if !agent.is_main() => agent.id.clone(),
        true if !profile.is_empty() => profile.to_owned(),
        true => "OpenClaw".to_owned(),
    });
    bot.descriptions.extend(theme);
    bot.instructions = Some(rest)
        .filter(|rest| !rest.is_empty())
        .into_iter()
        .chain(["SOUL.md", "AGENTS.md"].iter().filter_map(|name| own(name)))
        .collect();
    bot.memories = ["USER.md", "MEMORY.md"].iter().filter_map(|name| own(name)).collect();

    let said = bot.instructions.join("\n");
    let mentioned: Vec<&str> = ["BOOTSTRAP.md", "memory/YYYY-MM-DD.md"]
        .into_iter()
        .chain(RUNTIME)
        .filter(|name| said.contains(name))
        .collect();

    if !mentioned.is_empty() {
        bot.to_do.push(format!(
            "Its instructions mention files a nano doesn’t have: {}. Change those lines.",
            mentioned.join(", ")
        ));
    }

    let here = RUNTIME.iter().filter(|name| {
        let path = format!("{}{name}", agent.folder);

        paths.contains(&path)
    });
    bot.files.extend(here.map(|name| (*name).to_owned()));

    let all = days(agent, paths);
    for path in all.iter().take(MAX_DAYS) {
        if let Some(text) = files.get(*path).filter(|text| !text.trim().is_empty()) {
            let day = path.rsplit('/').next().unwrap_or(path).trim_end_matches(".md");
            bot.memories.push(format!("{day}\n{}", without_fields(text).trim()));
        }
    }

    if all.len() > MAX_DAYS {
        bot.left_out.push(format!(
            "{} of its daily notes. The newest {MAX_DAYS} come over.",
            all.len() - MAX_DAYS
        ));
    }

    match deeper_notes(agent, paths) {
        0 => {}
        1 => bot
            .left_out
            .push("A note in a folder inside its memory folder.".to_owned()),
        many => bot
            .left_out
            .push(format!("{many} notes in folders inside its memory folder.")),
    }

    add_skills(&mut bot, agent, Source::Openclaw, paths, files, left)?;

    Ok(bot)
}

fn hermes(
    agent: &Agent,
    paths: &[String],
    files: &Files,
    left: &mut usize,
    skipped: &mut Vec<Skipped>,
) -> Result<Bot, &'static str> {
    let mut bot = begin(if agent.id.is_empty() {
        "Hermes".to_owned()
    } else {
        agent.id.clone()
    });
    let own = |name: &str| own(agent, files, name);

    bot.instructions = ["SOUL.md", "AGENTS.md", "HERMES.md", ".hermes.md"]
        .iter()
        .filter_map(|name| own(name))
        .filter(|text| !is_first_soul(text))
        .collect();
    bot.memories = ["memories/USER.md", "memories/MEMORY.md"]
        .iter()
        .filter_map(|name| own(name))
        .flat_map(|text| entries(&text))
        .collect();
    let known = add_skills(&mut bot, agent, Source::Hermes, paths, files, left)?;

    let path = format!("{}cron/jobs.json", agent.folder);

    for job in jobs(files, &path, skipped).unwrap_or_default() {
        let schedule = &job["schedule"];
        let mut start = Start {
            said: text(&job["schedule_display"]),
            ..Start::default()
        };

        match schedule["kind"].as_str() {
            Some("cron") => start.cron = text(&schedule["expr"]),
            Some("interval") => start.minutes = schedule["minutes"].as_u64().and_then(|it| it.try_into().ok()),
            _ => {}
        }

        let mut routine = Routine {
            name: text(&job["name"]),
            instruction: text(&job["prompt"]),
            starts: vec![start],
            // Hermes finds one by its folder as well...
            skills: names(&job["skills"])
                .into_iter()
                .map(|name| known.get(&name).cloned().unwrap_or(name))
                .collect(),
            ..Routine::default()
        };

        if !text(&job["script"]).is_empty() {
            routine.unknown.push("script".to_owned());
        }

        if !["", "local"].contains(&text(&job["deliver"]).as_str()) {
            tell_where(&mut bot);
        }

        bot.routines.push(routine);
    }

    Ok(bot)
}

/// Hermes puts a line with only this between the things it remembers.
fn entries(text: &str) -> Vec<String> {
    let mut entries = vec![String::new()];

    for line in text.lines() {
        if line.trim() == "§" {
            entries.push(String::new());
        } else if let Some(last) = entries.last_mut() {
            last.push_str(line);
            last.push('\n');
        }
    }

    entries.retain(|entry| !entry.trim().is_empty());

    entries
}

fn is_first_soul(text: &str) -> bool {
    let text = words(text);

    HERMES_SOULS.iter().any(|start| text.starts_with(start))
        && HERMES_ENDS.iter().any(|end| text.ends_with(end))
        && text.len() < 1_000
}

fn begin(name: String) -> Bot {
    Bot {
        name,
        left_out: vec![
            "Its apps, channels and keys. They’re in files with passwords, which Nanocrew never opens.".to_owned(),
        ],
        ..Bot::default()
    }
}

/// What one of an agent's files says.
fn own(agent: &Agent, files: &Files, name: &str) -> Option<String> {
    let text = without_fields(files.get(&format!("{}{name}", agent.folder))?).trim();

    (!text.is_empty()).then(|| text.to_owned())
}

/// A text without what OpenClaw puts at the top of its own templates. Anything else between two lines is someone's
/// text.
fn without_fields(text: &str) -> &str {
    let is_templates = |top: &str| top.lines().any(|line| line.trim_end() == "read_when:");

    match read_manifest(text) {
        Some((_, rest)) if is_templates(&text[..text.len() - rest.len()]) => rest,
        _ => text,
    }
}

fn words(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_template(name: &str, text: &str) -> bool {
    let hash: String = Sha256::digest(words(text).as_bytes())[..8]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();

    TEMPLATES.contains(format!("{name} {hash}").as_str())
}

/// Its name, what it's like, and whatever else it says, from lines such as `- **Name:** Pip`.
fn identity(text: &str) -> (String, Option<String>, String) {
    let mut name = String::new();
    let mut themes = Vec::new();
    let mut rest = Vec::new();
    let mut lines = text.lines().peekable();

    while let Some(line) = lines.next() {
        let Some((field, value)) = line.trim_start_matches(['-', '*', '_', '`', ' ']).split_once(':') else {
            if !line.starts_with('#') && !line.trim_matches(['-', ' ']).is_empty() {
                rest.push(line.to_owned());
            }

            continue;
        };
        let (field, mut value) = (plain(field), plain(value));

        // Some versions have it on the line below...
        if value.is_empty()
            && let Some(next) = lines.next_if(|next| next.starts_with("  "))
        {
            value = plain(next);
        }

        // Hints about what to write are in brackets...
        if value.is_empty() || value.starts_with('(') {
            continue;
        }

        match field.to_lowercase().as_str() {
            "name" if name.is_empty() => value.clone_into(&mut name),
            "theme" | "creature" | "vibe" => themes.push(value.to_owned()),
            _ => rest.push(format!("{field}: {value}")),
        }
    }

    let theme = Some(themes.join(", ")).filter(|theme| !theme.is_empty());

    (name, theme, rest.join("\n"))
}

fn plain(text: &str) -> &str {
    text.trim_matches(['*', '_', '`', ' ', '\t'])
}

/// Gives back what each skill is called, by its folder.
fn add_skills(
    bot: &mut Bot,
    agent: &Agent,
    from: Source,
    paths: &[String],
    files: &Files,
    room: &mut usize,
) -> Result<HashMap<String, String>, &'static str> {
    let built_in = built_in(agent, files);
    let mut take = |text: &str| {
        *room = room.checked_sub(text.len()).ok_or(TOO_MUCH)?;

        Ok::<_, &'static str>(())
    };
    let mut known = HashMap::new();
    let mut folders = HashSet::new();
    let (mut left, mut more) = (0, 0);

    for (folder, path) in skills(agent, from, paths) {
        let last = last(&folder).to_owned();

        if built_in.contains(&last.to_lowercase()) {
            left += 1;

            continue;
        }

        if folders.len() == MAX_SKILLS {
            more += 1;

            continue;
        }

        let Some(text) = files.get(path) else {
            continue;
        };
        let (mut fields, steps) = read_manifest(text).unwrap_or((HashMap::new(), text));
        let name = fields.remove("name").unwrap_or_else(|| last.clone());

        if built_in.contains(&name.to_lowercase()) {
            left += 1;

            continue;
        }

        take(text)?;
        known.insert(last, name.clone());
        bot.skills.push(Skill {
            name,
            description: fields.remove("description").unwrap_or_default(),
            steps: steps.to_owned(),
            unknown: Vec::new(),
        });
        folders.insert(folder);
    }

    if more > 0 {
        bot.left_out
            .push(format!("{more} more skills. The first {MAX_SKILLS} were read."));
    }

    if left > 0 {
        let skills = if left == 1 { "skill" } else { "skills" };
        bot.left_out.push(format!(
            "{left} {skills} that came with Hermes, also if you changed them."
        ));
    }

    // Scripts and the like. A skill may not work without them, so they're named...
    for path in paths.iter().filter(|path| !path.ends_with("/SKILL.md")) {
        if let Some(folder) = ancestors(path).find(|above| folders.contains(*above)) {
            let above = ancestors(folder).next().unwrap_or_default();
            let name = &path[above.len()..];
            take(name)?;
            bot.files.push(name.to_owned());
        }
    }

    Ok(known)
}

/// Hand out the routines OpenClaw keeps for all its agents together.
fn give_jobs(homes: &Homes, files: &Files, bots: &mut [Bot], skipped: &mut Vec<Skipped>) {
    let mut known = HashSet::new();

    for home in homes.agents.iter().map(|agent| &agent.home) {
        if !known.insert(home) {
            continue;
        }

        let here: Vec<usize> = (0..bots.len()).filter(|at| homes.agents[*at].home == *home).collect();
        // What the command says is newer than a file that was left behind...
        let list = ["automations.json", "cron/jobs.json"]
            .iter()
            .find_map(|name| jobs(files, &format!("{home}{name}"), skipped));
        let Some(list) = list else {
            for at in here {
                bots[at].left_out.push(
                    "Its routines. OpenClaw only tells them with a command, which is in the first step.".to_owned(),
                );
            }

            continue;
        };

        for job in list {
            let id = text(&job["agentId"]);
            let is_for = |at: &&usize| {
                let agent = &homes.agents[**at];

                if ["", "main"].contains(&id.as_str()) {
                    agent.is_main()
                } else {
                    agent.id.eq_ignore_ascii_case(&id)
                }
            };
            // One that's called "main" is meant, even if an older one is still there...
            let mains = here.iter().find(|at| is_for(at) && homes.agents[**at].id == "main");
            let bot = mains.or_else(|| here.iter().find(is_for));
            let routine = openclaw_job(&job);

            match bot {
                Some(at) => {
                    if ["announce", "webhook"].contains(&text(&job["delivery"]["mode"]).as_str()) {
                        tell_where(&mut bots[*at]);
                    }

                    bots[*at].routines.push(routine);
                }
                None => skipped.push(Skipped {
                    name: format!("The routine “{}”", routine.name),
                    reason: NO_BOT,
                }),
            }
        }
    }
}

fn openclaw_job(job: &Value) -> Routine {
    let schedule = &job["schedule"];
    let payload = &job["payload"];
    let mut start = Start {
        timezone: text(&schedule["tz"]),
        ..Start::default()
    };

    match schedule["kind"].as_str() {
        Some("cron") => start.cron = text(&schedule["expr"]),
        Some("every") => {
            let seconds = schedule["everyMs"].as_u64().unwrap_or_default() / 1_000;
            start.said = format!("every {seconds} seconds");
            start.minutes = (seconds > 0 && seconds.is_multiple_of(60))
                .then(|| (seconds / 60).try_into().ok())
                .flatten();
        }
        Some("at") => start.said = format!("once, at {}", text(&schedule["at"])),
        Some(other) => start.said = other.to_owned(),
        None => {}
    }

    Routine {
        name: text(&job["name"]),
        instruction: [&payload["message"], &payload["text"]]
            .into_iter()
            .map(text)
            .find(|text| !text.is_empty())
            .unwrap_or_default(),
        starts: vec![start],
        ..Routine::default()
    }
}

fn tell_where(bot: &mut Bot) {
    let line = "Where its routines sent their results. Here they answer in the nano’s chat.";

    if !bot.left_out.iter().any(|known| known == line) {
        bot.left_out.push(line.to_owned());
    }
}

/// The routines in a file, if it's there and can be read. If not, it's said.
fn jobs(files: &Files, path: &str, skipped: &mut Vec<Skipped>) -> Option<Vec<Value>> {
    let text = files.get(path)?;
    let list = match serde_json::from_str(text) {
        Ok(Value::Array(list)) => Some(list),
        Ok(Value::Object(mut all)) => match all.remove("jobs") {
            Some(Value::Array(list)) => Some(list),
            _ => None,
        },
        _ => None,
    };

    if list.is_none() {
        skipped.push(Skipped {
            name: path.to_owned(),
            reason: if text.trim().is_empty() && path.ends_with("automations.json") {
                EMPTY
            } else {
                NOT_JSON
            },
        });
    }

    list
}

fn text(value: &Value) -> String {
    match value {
        Value::String(text) => text.trim().to_owned(),
        Value::Number(number) => number.to_string(),
        _ => String::new(),
    }
}

fn names(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|list| list.iter().map(text).filter(|name| !name.is_empty()).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use serde::Deserialize;

    use super::*;

    #[derive(Deserialize)]
    struct Case {
        source: Source,
        opened: Vec<String>,
        closed: Vec<String>,
    }

    /// The page sends what's opened here, and goes by the same cases.
    #[test]
    fn opens_only_what_it_needs() {
        let cases: Vec<Case> =
            serde_json::from_str(include_str!("../../../tests/fixtures/import-homes.json")).expect("cases");

        for case in cases {
            let paths: Vec<String> = case.closed.iter().chain(&case.opened).cloned().collect();
            let homes = Homes::find(&paths, case.source).expect("agents");
            let mut opened = homes.wanted(&paths, &Files::new());
            opened.extend(homes.agents.iter().map(Agent::built_in));
            opened.retain(|path| paths.contains(path));

            assert_eq!(opened, case.opened.into_iter().collect::<HashSet<_>>());
        }
    }

    #[test]
    fn keeps_all_that_an_identity_says() {
        let text = "# Who am I?\n\n- **Name:** Pip\n- **Creature:** ghost\n- **Vibe:** sharp and dry\n- **Avatar:**\n  \
                    _(a picture)_\n\nAlways sign as P.\n";

        assert_eq!(
            identity(text),
            (
                "Pip".to_owned(),
                Some("ghost, sharp and dry".to_owned()),
                "Always sign as P.".to_owned()
            )
        );
    }
}
