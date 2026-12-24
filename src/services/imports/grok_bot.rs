//! The format Grok Bot's bots write their setup in, as our prompt asks for it. A model wrote it, so fields can
//! have other names or kinds than they should.

use serde_json::{Map, Value};

use super::raw::{Bot, Group, Routine, Skill};

/// What to send to a bot there, so that it writes all of this down.
pub const PROMPT: &str = include_str!("grok-bot.md");

const FORMAT: &str = "grok-bot-export";
const VERSION: f64 = 1.0;

type Fields = Map<String, Value>;

/// Whether a text begins like an export, even when the rest of it is broken.
pub fn looks_like_one(text: &str) -> bool {
    let start: String = text.chars().take(300).filter(|char| !char.is_whitespace()).collect();

    start.contains(FORMAT) || start.contains("\"bots\":[") || start.contains("\"export_id\":")
}

pub fn is_newer(value: &Value) -> bool {
    value.get("format").and_then(Value::as_str) == Some(FORMAT)
        && value
            .get("version")
            .and_then(Value::as_f64)
            .is_some_and(|version| version > VERSION)
}

pub fn is_export(value: &Value) -> bool {
    let is_ours = value.get("format").is_none_or(|format| format == FORMAT);

    is_ours
        && ["bots", "groups"]
            .iter()
            .any(|list| value.get(list).is_some_and(Value::is_array))
}

/// One bot without anything around it. A skill has a name and instructions as well, so that isn't enough.
pub fn is_bot(value: &Value) -> bool {
    let own = ["export_id", "memories", "user_facts", "skills", "routines"];

    value.get("name").is_some() && own.iter().any(|field| value.get(field).is_some())
}

pub fn bots(export: &Value) -> impl Iterator<Item = Bot> {
    objects(export.get("bots")).map(bot)
}

pub fn groups(export: &Value) -> impl Iterator<Item = Group> {
    objects(export.get("groups")).map(|group| Group {
        id: first(group, &["export_id", "exportId", "id"]),
        name: first(group, &["name", "title"]),
        members: texts(
            group,
            &["members", "member_ids", "memberIds", "bot_ids", "botIds", "bots"],
            &["export_id", "exportId", "bot_id", "botId", "id", "name"],
        ),
    })
}

fn bot(bot: &Fields) -> Bot {
    Bot {
        id: first(bot, &["export_id", "exportId", "id"]),
        name: first(bot, &["name"]),
        title: first(bot, &["title", "role"]),
        description: first(bot, &["description"]),
        instructions: first(bot, &["instructions", "soul", "systemPrompt", "system_prompt"]),
        memories: texts(
            bot,
            &["memories", "memory", "user_facts", "userFacts"],
            &["text", "content", "memory", "fact", "value"],
        ),
        skills: objects(bot.get("skills"))
            .map(|skill| Skill {
                name: first(skill, &["name", "title"]),
                description: first(skill, &["description", "summary"]),
                steps: first(skill, &["instructions", "body", "content", "text"]),
            })
            .chain(names(bot, &["skills"]).map(|name| Skill {
                name,
                ..Skill::default()
            }))
            .collect(),
        routines: objects(bot.get("routines")).map(routine).collect(),
        apps: objects(bot.get("apps"))
            .chain(objects(bot.get("plugins")))
            .chain(objects(bot.get("integrations")))
            .map(|app| {
                (
                    first(app, &["name", "label", "id", "slug"]),
                    first(app, &["mcp_url", "mcpUrl", "url"]),
                )
            })
            .chain(names(bot, &["apps", "plugins", "integrations"]).map(|name| (name, String::new())))
            .collect(),
        files: texts(
            bot,
            &["workspace_files", "workspaceFiles", "files"],
            &["path", "name", "archive_path"],
        ),
    }
}

fn routine(routine: &Fields) -> Routine {
    Routine {
        name: first(routine, &["name", "title"]),
        instruction: first(routine, &["instruction", "prompt", "instructions", "task"]),
        trigger: first(routine, &["trigger"]).to_lowercase(),
        cron: first(routine, &["schedule_cron", "cron", "cronExpression"]),
        said: first(routine, &["schedule_text", "schedule", "when"]),
        timezone: first(routine, &["timezone", "timeZone", "tz"]),
        skills: texts(routine, &["skills"], &["name"]),
        details: first(routine, &["trigger_details", "details"]),
    }
}

fn objects(list: Option<&Value>) -> impl Iterator<Item = &Fields> {
    list.and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
}

/// What's in some lists as plain text.
fn names<'a>(fields: &'a Fields, lists: &'a [&str]) -> impl Iterator<Item = String> + 'a {
    lists
        .iter()
        .filter_map(|list| fields.get(*list)?.as_array())
        .flatten()
        .filter_map(text)
}

/// Everything in some lists, whether it's a text or an object that has one.
fn texts(fields: &Fields, lists: &[&str], inside: &[&str]) -> Vec<String> {
    lists
        .iter()
        .filter_map(|list| fields.get(*list)?.as_array())
        .flatten()
        .filter_map(|item| match item.as_object() {
            Some(item) => Some(first(item, inside)).filter(|text| !text.is_empty()),
            None => text(item),
        })
        .collect()
}

/// The first of some fields that says anything.
fn first(fields: &Fields, names: &[&str]) -> String {
    names
        .iter()
        .find_map(|name| text(fields.get(*name)?))
        .unwrap_or_default()
}

fn text(value: &Value) -> Option<String> {
    let text = match value {
        Value::String(text) => text.trim().to_owned(),
        Value::Number(number) => number.to_string(),
        _ => return None,
    };

    (!text.is_empty()).then_some(text)
}
