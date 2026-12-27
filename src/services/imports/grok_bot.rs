//! The format Grok Bot's bots write their setup in, as our prompt asks for it. A model wrote it, so fields can
//! have other names or kinds than they should.

use std::borrow::Cow;

use serde_json::{Map, Value};

use super::raw::{Bot, Group, Routine, Skill, Start};

/// What to send to a bot there, so that it writes all of this down.
pub const PROMPT: &str = include_str!("grok-bot.md");

/// The field that says it's ours, with the version of the form.
const MARK: &str = "nanocrew";
/// The name of a form that other apps read too, with fields of its own.
const FORMAT: &str = "grok-bot-export";
const VERSION: f64 = 1.0;
const BOTS: [&str; 2] = ["crew", "bots"];
const GROUPS: [&str; 2] = ["teams", "groups"];

type Fields = Map<String, Value>;

/// Everything we know of a bot, a skill and a routine. Whatever else there is gets named, so nobody thinks
/// it came along.
struct Known {
    /// Only the first of these that says anything is used.
    one_of: &'static [&'static [&'static str]],
    all_of: &'static [&'static [&'static str]],
}

const BOT_FIELDS: Known = Known {
    one_of: &[TITLE],
    all_of: &[
        ID,
        &["name"],
        DESCRIPTION,
        INSTRUCTIONS,
        MEMORIES,
        SKILLS,
        ROUTINES,
        APPS,
        FILES,
    ],
};
const SKILL_FIELDS: Known = Known {
    one_of: &[NAME, SUMMARY],
    all_of: &[ID, STEPS],
};
const ROUTINE_FIELDS: Known = Known {
    one_of: &[NAME, TRIGGER, CRON, SAID, TIMEZONE, DETAILS],
    all_of: &[ID, TASK, USES, STARTS, STATE],
};
const GROUP_FIELDS: Known = Known {
    one_of: &[NAME],
    all_of: &[ID, MEMBERS],
};
const EXPORT_FIELDS: Known = Known {
    one_of: &[],
    all_of: &[&["format", "version", MARK], &BOTS, &GROUPS],
};

const ID: &[&str] = &["key", "export_id", "exportId", "id"];
const NAME: &[&str] = &["name", "title"];
const MEMBERS: &[&str] = &["who", "members", "member_ids", "memberIds", "bot_ids", "botIds", "bots"];
const TITLE: &[&str] = &["title", "role"];
const DESCRIPTION: &[&str] = &["job", "description", "summary", "purpose"];
const INSTRUCTIONS: &[&str] = &[
    "how_it_works",
    "instructions",
    "soul",
    "systemPrompt",
    "system_prompt",
    "prompt",
    "persona",
    "rules",
    "standing_rules",
    "standingRules",
    "guidelines",
];
const MEMORIES: &[&str] = &[
    "remembers",
    "about_owner",
    "memories",
    "memory",
    "user_facts",
    "userFacts",
];
const SKILLS: &[&str] = &["skills"];
const ROUTINES: &[&str] = &["routines"];
const APPS: &[&str] = &["connected", "apps", "plugins", "integrations"];
const FILES: &[&str] = &["own_files", "workspace_files", "workspaceFiles", "files"];
const SUMMARY: &[&str] = &["use_when", "description", "summary"];
const STEPS: &[&str] = &["how", "instructions", "steps", "body", "content", "text"];
const TASK: &[&str] = &["does", "instruction", "prompt", "instructions", "task"];
const USES: &[&str] = &["uses", "skills"];
const STARTS: &[&str] = &["starts"];
const TRIGGER: &[&str] = &["trigger"];
const CRON: &[&str] = &["schedule_cron", "cron", "cronExpression", "expression"];
const SAID: &[&str] = &["schedule_text", "schedule", "when"];
const TIMEZONE: &[&str] = &["timezone", "timeZone", "tz"];
const DETAILS: &[&str] = &["trigger_details", "triggerDetails", "details"];
/// Every routine comes over paused, whatever it was.
const STATE: &[&str] = &["enabled", "active", "paused", "status"];

/// Whether a text begins like an export or a bot, even when the rest of it is broken.
pub fn looks_like_one(text: &str) -> bool {
    let start: String = text.chars().take(2_000).collect();
    // Only this one, and not the next...
    let end = ["\n{", "\n```"].iter().filter_map(|next| start.find(next)).min();
    let start: String = start[..end.unwrap_or(start.len())]
        .chars()
        .filter(|char| !char.is_whitespace())
        .collect();
    let own = [
        MARK,
        "crew",
        "how_it_works",
        "remembers",
        "about_owner",
        "export_id",
        "bots",
        "instructions",
        "memories",
        "user_facts",
        "skills",
        "routines",
    ];

    start.contains(FORMAT) || own.iter().any(|field| start.contains(&format!("\"{field}\":")))
}

pub fn is_newer(value: &Value) -> bool {
    let version = if value.get("format").and_then(Value::as_str) == Some(FORMAT) {
        value.get("version")
    } else {
        value.get(MARK)
    };

    version.and_then(Value::as_f64).is_some_and(|version| version > VERSION)
}

pub fn is_export(value: &Value) -> bool {
    let is_ours = value.get("format").is_none_or(|format| format == FORMAT);

    is_ours
        && BOTS
            .iter()
            .chain(&GROUPS)
            .any(|list| value.get(list).is_some_and(|list| list.is_array() || list.is_object()))
}

/// One bot without anything around it. A skill has a name and instructions as well, so that isn't enough, and
/// routines and groups have some fields of a bot too.
pub fn is_bot(value: &Value) -> bool {
    let own = [
        "how_it_works",
        "remembers",
        "about_owner",
        "export_id",
        "memories",
        "user_facts",
        "skills",
        "routines",
    ];
    let others = [
        "who",
        "does",
        "starts",
        "members",
        "trigger",
        "schedule_cron",
        "schedule",
        "instruction",
    ];
    let has = |fields: &[&str]| fields.iter().any(|field| value.get(field).is_some());

    has(&["name"]) && has(&own) && !has(&others)
}

/// What else is in an export, by name.
pub fn others(export: &Value) -> Vec<String> {
    export
        .as_object()
        .map(|export| unknown(export, &EXPORT_FIELDS))
        .unwrap_or_default()
}

pub fn bots(export: &Value) -> impl Iterator<Item = Bot> {
    BOTS.iter()
        .flat_map(|list| items(export.get(list)))
        .map(|(name, value)| bot(name, value))
}

pub fn groups(export: &Value) -> impl Iterator<Item = Group> {
    let groups = GROUPS.iter().flat_map(|list| items(export.get(list)));

    groups.map(|(name, value)| {
        let group = fields(name, value);

        Group {
            id: first(&group, ID),
            name: first(&group, NAME),
            unknown: unknown(&group, &GROUP_FIELDS),
            members: named(
                &group,
                MEMBERS,
                &["key", "export_id", "exportId", "bot_id", "botId", "id", "name"],
            ),
        }
    })
}

fn bot(name: Option<&str>, value: &Value) -> Bot {
    let bot = &fields(name, value);

    Bot {
        id: first(bot, ID),
        name: first(bot, &["name"]),
        title: first(bot, TITLE),
        descriptions: every(bot, DESCRIPTION),
        instructions: every(bot, INSTRUCTIONS),
        memories: MEMORIES
            .iter()
            .flat_map(|list| items(bot.get(*list)))
            .map(|(name, value)| memory(name, value))
            .filter(|memory| !memory.is_empty())
            .collect(),
        skills: items(bot.get("skills"))
            .into_iter()
            .map(|(name, value)| {
                let skill = &fields(name, value);

                Skill {
                    name: first(skill, NAME),
                    description: first(skill, SUMMARY),
                    steps: every(skill, STEPS).join("\n\n"),
                    to_do: Vec::new(),
                    unknown: unknown(skill, &SKILL_FIELDS),
                }
            })
            .collect(),
        routines: items(bot.get("routines"))
            .into_iter()
            .map(|(name, value)| routine(fields(name, value)))
            .collect(),
        apps: APPS
            .iter()
            .flat_map(|list| items(bot.get(*list)))
            .map(|(name, value)| {
                let app = &fields(name, value);

                (
                    first(app, &["name", "label", "id", "slug"]),
                    first(app, &["mcp_url", "mcpUrl", "url"]),
                )
            })
            .collect(),
        files: named(bot, FILES, &["path", "name", "archive_path"]),
        unknown: unknown(bot, &BOT_FIELDS),
        ..Bot::default()
    }
}

fn routine(routine: Cow<Fields>) -> Routine {
    let mut starts: Vec<Start> = items(routine.get("starts"))
        .into_iter()
        .map(|(name, value)| start(name, value))
        .collect();
    let mut routine = routine;

    // Some say it all in one place...
    for part in ["trigger", "schedule"] {
        if !routine.get(part).is_some_and(Value::is_object) {
            continue;
        }

        let routine = routine.to_mut();
        let Some(Value::Object(inside)) = routine.remove(part) else {
            continue;
        };

        let mut rest = Fields::new();

        for (name, value) in inside {
            let name = if name == "type" || name == "kind" {
                "trigger".to_owned()
            } else {
                name
            };
            let is_known = [TRIGGER, CRON, SAID, TIMEZONE, DETAILS]
                .iter()
                .any(|names| names.contains(&name.as_str()));

            if is_known && routine.get(&name).is_none_or(is_empty) {
                routine.insert(name, value);
            } else {
                rest.insert(name, value);
            }
        }

        // What it says in its own way is at least there to read...
        if let Some(rest) = words(&Value::Object(rest)) {
            let is_schedule = part == "schedule" || first(routine, TRIGGER).to_lowercase().contains("schedule");
            let (field, names) = if is_schedule {
                (SAID[0], SAID)
            } else {
                (DETAILS[0], DETAILS)
            };
            let said = [first(routine, names), rest];

            routine.insert(field.to_owned(), said.join("\n").trim().into());
        }
    }

    let own = Start {
        trigger: first(&routine, TRIGGER).to_lowercase(),
        cron: first(&routine, CRON),
        said: first(&routine, SAID),
        timezone: first(&routine, TIMEZONE),
        details: first(&routine, DETAILS),
        ..Start::default()
    };

    let timezone = own.timezone.clone();

    // It's the same as saying nothing...
    for start in starts.iter_mut().filter(|start| start.timezone == timezone) {
        start.timezone.clear();
    }

    // It can have a list and still say something beside it...
    let says_more = [&own.cron, &own.said, &own.details].iter().any(|part| !part.is_empty())
        || !["", "schedule"].contains(&own.trigger.as_str())
            && !starts.iter().any(|start| start.trigger == own.trigger);

    if starts.is_empty() || says_more {
        starts.push(own);
    }

    Routine {
        name: first(&routine, NAME),
        instruction: every(&routine, TASK).join("\n\n"),
        starts,
        timezone,
        skills: uses(&routine),
        unknown: unknown(&routine, &ROUTINE_FIELDS),
        only_when: Vec::new(),
    }
}

fn uses(routine: &Fields) -> Vec<String> {
    named(routine, USES, &["name"])
}

/// One of the things that start a routine.
fn start(name: Option<&str>, value: &Value) -> Start {
    let Some(start) = value.as_object() else {
        return Start {
            trigger: name.unwrap_or("schedule").to_lowercase(),
            said: words(value).unwrap_or_default(),
            ..Start::default()
        };
    };
    let kinds = ["on", "trigger", "type", "kind"];
    let said = ["words", "schedule_text", "schedule", "when"];
    let from = first(start, &["from"]);
    let known = [&kinds[..], CRON, &said, TIMEZONE];
    // What it says in its own way is at least there to read...
    let details: Vec<String> = start
        .iter()
        .filter(|(field, _)| !known.iter().any(|names| names.contains(&field.as_str())))
        .filter_map(|(field, value)| {
            let text = words(value)?;

            Some(if ["from", "about"].contains(&field.as_str()) {
                text
            } else {
                format!("{field}: {text}")
            })
        })
        .collect();
    let trigger = Some(first(start, &kinds))
        .filter(|kind| !kind.is_empty())
        .unwrap_or_else(|| name.unwrap_or_default().to_owned())
        .to_lowercase();
    let from = from.to_lowercase();

    Start {
        // Some services have a name of their own here...
        trigger: if trigger == "webhook" && ["linear", "sentry", "pagerduty"].contains(&from.as_str()) {
            from
        } else {
            trigger
        },
        cron: first(start, CRON),
        said: first(start, &said),
        timezone: first(start, TIMEZONE),
        details: details.join(", "),
        ..Start::default()
    }
}

/// One thing it remembers, with everything that was said about it.
fn memory(name: Option<&str>, value: &Value) -> String {
    let Some(memory) = value.as_object() else {
        return [name.map(str::to_owned), words(value)]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(": ");
    };
    let own = ["text", "content", "memory", "fact", "value"];
    let labels = ["title", "name", "key", "topic"];
    let label = name.map(str::to_owned).unwrap_or_else(|| first(memory, &labels));
    let text = every(memory, &own).join("\n");
    let rest: Vec<String> = memory
        .iter()
        .filter(|(field, _)| {
            ![&own[..], &labels, ID]
                .iter()
                .any(|known| known.contains(&field.as_str()))
        })
        .filter_map(|(field, value)| Some(format!("{field}: {}", words(value)?)))
        .collect();
    let text = [label, text]
        .into_iter()
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join(": ");

    match (text.is_empty(), rest.is_empty()) {
        (_, true) => text,
        (true, false) => rest.join(", "),
        (false, false) => format!("{text} ({})", rest.join(", ")),
    }
}

/// What's in a list, or in an object that stands for one, with the name each has in there.
fn items(value: Option<&Value>) -> Vec<(Option<&str>, &Value)> {
    match value {
        Some(Value::Array(list)) => list
            .iter()
            .filter(|value| !is_empty(value))
            .map(|value| (None, value))
            .collect(),
        Some(Value::Object(one)) if one.contains_key("name") || one.contains_key("text") => {
            value.map(|value| (None, value)).into_iter().collect()
        }
        Some(Value::Object(list)) => list
            .iter()
            .filter(|(_, value)| !is_empty(value))
            .map(|(name, value)| (Some(name.as_str()), value))
            .collect(),
        Some(value) if !is_empty(value) => vec![(None, value)],
        _ => Vec::new(),
    }
}

/// The fields of one thing. If there's only a text, that's its name, or what it says if it has one already.
fn fields<'a>(name: Option<&str>, value: &'a Value) -> Cow<'a, Fields> {
    let mut fields = value
        .as_object()
        .map_or_else(|| Cow::Owned(Fields::new()), Cow::Borrowed);

    match (name, words(value).filter(|_| !value.is_object())) {
        (Some(name), text) => {
            if !fields.contains_key("name") {
                fields.to_mut().insert("name".to_owned(), name.into());
            }

            if let Some(text) = text {
                fields.to_mut().insert("instructions".to_owned(), text.into());
            }
        }
        (None, Some(text)) => {
            fields.to_mut().insert("name".to_owned(), text.into());
        }
        (None, None) => {}
    }

    fields
}

/// Everything in some lists, by what it's called there.
fn named(fields: &Fields, lists: &[&str], inside: &[&str]) -> Vec<String> {
    lists
        .iter()
        .flat_map(|list| items(fields.get(*list)))
        .filter_map(|(name, value)| match value.as_object() {
            Some(item) => Some(first(item, inside))
                .filter(|text| !text.is_empty())
                .or_else(|| name.map(str::to_owned)),
            None => words(value),
        })
        .collect()
}

/// The first of some fields that says anything.
fn first(fields: &Fields, names: &[&str]) -> String {
    names
        .iter()
        .find_map(|name| words(fields.get(*name)?))
        .unwrap_or_default()
}

/// What each of some fields says.
fn every(fields: &Fields, names: &[&str]) -> Vec<String> {
    names.iter().filter_map(|name| words(fields.get(*name)?)).collect()
}

/// The names of the fields that say something and that nothing here uses.
fn unknown(fields: &Fields, known: &Known) -> Vec<String> {
    let used = known.one_of.iter().filter_map(|names| {
        let first = names.iter().find(|name| fields.get(**name).and_then(words).is_some())?;

        Some((names, first))
    });
    // Once, or it would read all of them again for each field...
    let used: Vec<_> = used.collect();
    let is_repeated = |name: &str| {
        used.iter()
            .any(|(names, first)| name == **first || names.contains(&name) && fields.get(name) == fields.get(**first))
    };

    fields
        .iter()
        .filter(|(name, value)| {
            !is_empty(value) && !is_repeated(name) && !known.all_of.iter().any(|names| names.contains(&name.as_str()))
        })
        .map(|(name, _)| name.clone())
        .collect()
}

fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) => true,
        Value::String(text) => text.trim().is_empty(),
        Value::Array(list) => list.iter().all(is_empty),
        Value::Object(fields) => fields.values().all(is_empty),
        _ => false,
    }
}

/// Whatever something says, as text.
fn words(value: &Value) -> Option<String> {
    let text = match value {
        Value::Null => return None,
        Value::Bool(value) => value.to_string(),
        Value::Number(number) => number.to_string(),
        Value::String(text) => text.trim().to_owned(),
        Value::Array(list) => list.iter().filter_map(words).collect::<Vec<_>>().join("\n"),
        Value::Object(fields) => fields
            .iter()
            .filter_map(|(name, value)| Some(format!("{name}: {}", words(value)?)))
            .collect::<Vec<_>>()
            .join("\n"),
    };

    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::super::raw::Room;
    use super::*;

    /// Anything that's said once and copied into each entry of a list turns a small file into a very large one.
    #[test]
    fn nothing_is_repeated_for_each_entry_of_a_list() {
        let every: Vec<&str> = [
            ID,
            NAME,
            MEMBERS,
            TITLE,
            DESCRIPTION,
            INSTRUCTIONS,
            MEMORIES,
            SKILLS,
            ROUTINES,
            APPS,
            FILES,
            SUMMARY,
            STEPS,
            TASK,
            USES,
            STARTS,
            TRIGGER,
            CRON,
            SAID,
            TIMEZONE,
            DETAILS,
            STATE,
        ]
        .concat();
        let long = "A".repeat(20_000);

        for list in &every {
            for field in every.iter().filter(|field| *field != list) {
                for entry in [json!("x"), json!({ "name": "x", "on": "schedule" })] {
                    let entries: Vec<Value> = vec![entry; 100];
                    let part = json!({ *list: entries, *field: long });
                    let export = json!({ "bots": [part, { "name": "b", "routines": [part], "skills": [part] }] });
                    let export = json!({ "bots": export["bots"], "groups": [part] });
                    let mut room = Room(400_000);

                    assert!(bots(&export).all(|bot| room.takes(&bot)), "{field} beside {list}");
                    assert!(groups(&export).all(|group| room.takes(&group)), "{field} beside {list}");
                }
            }
        }
    }
}
