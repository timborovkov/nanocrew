//! Reads the folders OpenClaw and Hermes keep their agents in, or a backup of one. Only files we know are
//! opened. Those with settings and keys never are.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::LazyLock;
use std::time::Instant;

use serde_json::Value;
use sha2::{Digest, Sha256};

use super::documents::{MAX_BYTES, decode};
use super::raw::{Bot, Routine, Skill};
use super::{File, MAX_BOTS, Skipped, Source, TOO_MANY};
use crate::actions::skill_imports::read_manifest;
use crate::services::tarball;
use crate::services::zip::{Zip, is_zip};

/// Notes of single days, of which an older one rarely matters. The page has the same limit.
const MAX_DAYS: usize = 30;
const MAX_SKILLS: usize = 400;

const NO_ROOM: &str =
    "There’s more than 4 MB of text in this. If it’s a backup, unpack it and choose the folder instead.";
const UNKNOWN: &str = "It isn’t a file Nanocrew looks for.";
const NOT_TEXT: &str = "It isn’t text.";
const NOT_JSON: &str = "It’s broken, so its routines stay behind.";
const NO_BOT: &str = "The bot it’s for isn’t in this.";

/// Files the app itself goes by, so nothing here does.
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
    let (packed, loose): (Vec<_>, Vec<_>) = files
        .iter()
        .partition(|file| is_zip(&file.bytes) || tarball::is_gzip(&file.bytes));

    for file in packed {
        let found = if is_zip(&file.bytes) {
            read_zip(&file.bytes, from, &mut room, &mut skipped)?
        } else {
            let paths = tarball::paths(&file.bytes, until)?;
            let wanted = Homes::find(&paths, from).wanted(&paths);
            let read = tarball::read(&file.bytes, &wanted, &mut room, until)?.ok_or(NO_ROOM)?;

            (paths, texts(read, &mut skipped))
        };

        add(found, from, &mut bots, &mut skipped)?;
    }

    if !loose.is_empty() {
        let names: Vec<String> = loose.iter().map(|file| file.name.clone()).collect();
        let wanted = Homes::find(&names, from).wanted(&names);
        let (known, unknown): (Vec<_>, Vec<_>) = loose.into_iter().partition(|file| wanted.contains(&file.name));

        skipped.extend(unknown.into_iter().map(|file| Skipped {
            name: file.name.clone(),
            reason: UNKNOWN,
        }));

        let size = known.iter().map(|file| file.bytes.len()).sum();
        room.checked_sub(size).ok_or(NO_ROOM)?;

        let read = known
            .into_iter()
            .map(|file| (file.name.clone(), file.bytes.clone()))
            .collect();
        add((names, texts(read, &mut skipped)), from, &mut bots, &mut skipped)?;
    }

    Ok((bots, skipped))
}

fn read_zip(
    bytes: &[u8],
    from: Source,
    room: &mut usize,
    skipped: &mut Vec<Skipped>,
) -> Result<(Vec<String>, Files), &'static str> {
    let zip = Zip::open(bytes)?;
    let plain = |path: &str| path.strip_prefix("./").unwrap_or(path).to_owned();
    let paths: Vec<String> = zip.entries().iter().map(|entry| plain(&entry.path)).collect();
    let wanted = Homes::find(&paths, from).wanted(&paths);
    let mut read = Vec::new();

    for (entry, path) in zip.entries().iter().zip(&paths) {
        if !wanted.contains(path) {
            continue;
        }

        match zip.read(entry, room) {
            Ok(contents) => read.push((path.clone(), contents)),
            Err(_) if *room == 0 => return Err(NO_ROOM),
            Err(reason) => skipped.push(Skipped {
                name: path.clone(),
                reason,
            }),
        }
    }

    Ok((paths, texts(read, skipped)))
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

fn add(
    (paths, files): (Vec<String>, Files),
    from: Source,
    bots: &mut Vec<Bot>,
    skipped: &mut Vec<Skipped>,
) -> Result<(), &'static str> {
    let homes = Homes::find(&paths, from);

    if bots.len() + homes.agents.len() > MAX_BOTS {
        return Err(TOO_MANY);
    }

    let mut found: Vec<Bot> = homes
        .agents
        .iter()
        .map(|agent| match from {
            Source::Hermes => hermes(agent, &paths, &files, skipped),
            _ => openclaw(agent, &paths, &files),
        })
        .collect();

    if from != Source::Hermes {
        give_jobs(&homes, &files, &mut found, skipped);
    }

    bots.extend(found);

    Ok(())
}

/// One agent's folder, by the start of all paths in it.
struct Agent {
    folder: String,
    /// The folder that has what all agents share.
    home: String,
    id: String,
}

struct Homes {
    agents: Vec<Agent>,
    from: Source,
}

impl Homes {
    /// The folders that have an agent's own files right in them.
    fn find(paths: &[String], from: Source) -> Self {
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

            kept.insert(folder);

            let name = folder.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
            let id = match (from, inside) {
                (_, Some(_)) => name,
                (Source::Hermes, None) if folder.contains("profiles/") => name,
                (Source::Hermes, None) => "",
                (_, None) => name.strip_prefix("workspace-").unwrap_or_default(),
            };

            agents.push(Agent {
                folder: folder.to_owned(),
                home: ancestors(above.unwrap_or(folder)).next().unwrap_or_default().to_owned(),
                id: id.to_owned(),
            });
        }

        Self { agents, from }
    }

    /// Everything that's opened.
    fn wanted(&self, paths: &[String]) -> HashSet<String> {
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
                "skills/.bundled_manifest",
                "cron/jobs.json",
            ];
            wanted.extend(own.iter().chain(&RUNTIME).map(|name| format!("{}{name}", agent.folder)));
            wanted.extend(days(agent, paths).into_iter().take(MAX_DAYS).cloned());
            wanted.extend(self.skills(agent, paths).into_iter().map(|(_, path)| path.to_owned()));
            wanted.extend(["automations.json", "cron/jobs.json"].map(|name| format!("{}{name}", agent.home)));
        }

        wanted
    }

    fn skills<'a>(&self, agent: &Agent, paths: &'a [String]) -> Vec<(String, &'a str)> {
        skills(agent, self.from, paths)
    }
}

fn may_have_agents(folder: &str) -> bool {
    let is_hidden = folder.starts_with('.') && ![".openclaw", ".hermes"].contains(&folder);

    !is_hidden && !["__MACOSX", "node_modules", "sessions", "skills", "templates"].contains(&folder)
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

    let mut found: Vec<_> = starts
        .iter()
        .flat_map(|start| {
            paths.iter().filter_map(move |path| {
                let folder = path.strip_prefix(start)?.strip_suffix("/SKILL.md")?;

                (!folder.split('/').any(|part| part.starts_with('.')))
                    .then(|| (format!("{start}{folder}/"), path.as_str()))
            })
        })
        .collect();
    found.truncate(MAX_SKILLS);

    found
}

fn openclaw(agent: &Agent, paths: &[String], files: &Files) -> Bot {
    let own = |name: &str| own(agent, files, name).filter(|text| !is_template(name, text));
    let (name, theme) = own("IDENTITY.md").map(|text| identity(&text)).unwrap_or_default();
    let mut bot = begin(match (name.is_empty(), agent.id.is_empty()) {
        (false, _) => name,
        (true, false) => agent.id.clone(),
        (true, true) => "OpenClaw".to_owned(),
    });
    bot.descriptions.extend(theme);
    bot.instructions = ["SOUL.md", "AGENTS.md"].iter().filter_map(|name| own(name)).collect();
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

    for name in RUNTIME {
        let is_used = own(name).is_some_and(|text| {
            text.lines()
                .any(|line| !line.trim().is_empty() && !line.starts_with(['#', '`']))
        });

        if is_used {
            bot.files.push(name.to_owned());
        }
    }

    let all = days(agent, paths);
    let mut used = 0;

    for path in all.iter().take(MAX_DAYS) {
        if let Some(text) = files.get(*path).filter(|text| !text.trim().is_empty()) {
            let day = path.rsplit('/').next().unwrap_or(path).trim_end_matches(".md");
            bot.memories.push(format!("{day}\n{}", without_fields(text).trim()));
            used += 1;
        }
    }

    if all.len() > used {
        bot.left_out.push(format!(
            "{} of its daily notes. The newest {MAX_DAYS} come over.",
            all.len() - used
        ));
    }

    add_skills(&mut bot, agent, Source::Openclaw, paths, files);

    bot
}

fn hermes(agent: &Agent, paths: &[String], files: &Files, skipped: &mut Vec<Skipped>) -> Bot {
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
    add_skills(&mut bot, agent, Source::Hermes, paths, files);

    let path = format!("{}cron/jobs.json", agent.folder);

    for job in jobs(files, &path, skipped) {
        let schedule = &job["schedule"];
        let mut routine = Routine {
            name: text(&job["name"]),
            instruction: text(&job["prompt"]),
            said: text(&job["schedule_display"]),
            skills: names(&job["skills"]),
            ..Routine::default()
        };

        match schedule["kind"].as_str() {
            Some("cron") => routine.cron = text(&schedule["expr"]),
            Some("interval") => routine.minutes = schedule["minutes"].as_u64().and_then(|it| it.try_into().ok()),
            _ => {}
        }

        if !text(&job["script"]).is_empty() {
            routine.unknown.push("script".to_owned());
        }

        if !["", "local"].contains(&text(&job["deliver"]).as_str()) {
            tell_where(&mut bot);
        }

        bot.routines.push(routine);
    }

    bot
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

/// A text without the fields that may be at its top.
fn without_fields(text: &str) -> &str {
    read_manifest(text).map_or(text, |(_, rest)| rest)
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

/// Its name and what it's like, from lines such as `- **Name:** Pip`.
fn identity(text: &str) -> (String, Option<String>) {
    let mut fields = HashMap::new();
    let mut lines = text.lines().peekable();

    while let Some(line) = lines.next() {
        let line = line.trim_start_matches(['-', '*', '_', '`', ' ']);
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let mut value = plain(value).to_owned();

        // Some versions have it on the line below...
        if value.is_empty()
            && let Some(next) = lines.peek().filter(|next| next.starts_with("  "))
        {
            value = plain(next).to_owned();
        }

        // Hints about what to write are in brackets...
        if !value.is_empty() && !value.starts_with('(') {
            fields.entry(plain(name).to_lowercase()).or_insert(value);
        }
    }

    let theme = ["theme", "creature", "vibe"]
        .iter()
        .find_map(|name| fields.remove(*name));

    (fields.remove("name").unwrap_or_default(), theme)
}

fn plain(text: &str) -> &str {
    text.trim_matches(['*', '_', '`', ' ', '\t'])
}

fn add_skills(bot: &mut Bot, agent: &Agent, from: Source, paths: &[String], files: &Files) {
    let built_in: HashSet<String> = files
        .get(&format!("{}skills/.bundled_manifest", agent.folder))
        .into_iter()
        .flat_map(|list| list.lines())
        .filter_map(|line| line.split(':').next())
        .map(|name| name.trim().to_lowercase())
        .collect();
    let mut folders = HashSet::new();
    let mut left = 0;

    for (folder, path) in skills(agent, from, paths) {
        let Some(text) = files.get(path) else {
            continue;
        };
        let (mut fields, steps) = read_manifest(text).unwrap_or((HashMap::new(), text));
        let last = folder.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
        let name = fields.remove("name").unwrap_or_else(|| last.to_owned());

        if [name.as_str(), last]
            .iter()
            .any(|name| built_in.contains(&name.to_lowercase()))
        {
            left += 1;

            continue;
        }

        bot.skills.push(Skill {
            name,
            description: fields.remove("description").unwrap_or_default(),
            steps: steps.to_owned(),
            unknown: Vec::new(),
        });
        folders.insert(folder);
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
            bot.files.push(path[above.len()..].to_owned());
        }
    }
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
        let Some(path) = ["automations.json", "cron/jobs.json"]
            .iter()
            .map(|name| format!("{home}{name}"))
            .find(|path| files.contains_key(path))
        else {
            for at in here {
                bots[at].left_out.push(
                    "Its routines. OpenClaw only tells them with a command, which is in the first step.".to_owned(),
                );
            }

            continue;
        };

        for job in jobs(files, &path, skipped) {
            let id = text(&job["agentId"]);
            let id = if id == "main" { "" } else { &id };
            let bot = here
                .iter()
                .find(|at| homes.agents[**at].id.eq_ignore_ascii_case(id))
                .or(here.first().filter(|_| here.len() == 1));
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
    let mut routine = Routine {
        name: text(&job["name"]),
        instruction: [&payload["message"], &payload["text"]]
            .into_iter()
            .map(text)
            .find(|text| !text.is_empty())
            .unwrap_or_default(),
        timezone: text(&schedule["tz"]),
        ..Routine::default()
    };

    match schedule["kind"].as_str() {
        Some("cron") => routine.cron = text(&schedule["expr"]),
        Some("every") => {
            let seconds = schedule["everyMs"].as_u64().unwrap_or_default() / 1_000;
            routine.said = format!("every {seconds} seconds");
            routine.minutes = (seconds > 0 && seconds.is_multiple_of(60))
                .then(|| (seconds / 60).try_into().ok())
                .flatten();
        }
        Some("at") => routine.said = format!("once, at {}", text(&schedule["at"])),
        Some(other) => routine.said = other.to_owned(),
        None => {}
    }

    routine
}

fn tell_where(bot: &mut Bot) {
    let line = "Where its routines sent their results. Here they answer in the nano’s chat.";

    if !bot.left_out.iter().any(|known| known == line) {
        bot.left_out.push(line.to_owned());
    }
}

fn jobs(files: &Files, path: &str, skipped: &mut Vec<Skipped>) -> Vec<Value> {
    let Some(text) = files.get(path).filter(|text| !text.trim().is_empty()) else {
        return Vec::new();
    };
    let list = match serde_json::from_str(text) {
        Ok(Value::Array(list)) => Some(list),
        Ok(Value::Object(mut all)) => match all.remove("jobs") {
            Some(Value::Array(list)) => Some(list),
            _ => None,
        },
        _ => None,
    };

    list.unwrap_or_else(|| {
        skipped.push(Skipped {
            name: path.to_owned(),
            reason: NOT_JSON,
        });

        Vec::new()
    })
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
