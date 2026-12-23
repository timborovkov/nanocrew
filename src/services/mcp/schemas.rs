//! Checks the tools a server offers before anyone sees them. Their names, descriptions and inputs
//! come from the server, so they can be anything.

use std::fmt::Write;

use rmcp::model::Tool;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use super::{MAX_TOOLS, json_schema};
use crate::services::api::Operation;

/// Providers accept names of up to 64 letters, digits, `_` and `-`.
const MAX_MODEL_NAME: usize = 64;
const MAX_NAME_CHARS: usize = 128;
const MAX_DESCRIPTION_CHARS: usize = 4_000;
const MAX_SCHEMA_BYTES: usize = 32 * 1024;
/// Everything here walks inputs by calling itself, so this comes before any other check.
const MAX_DEPTH: usize = 32;
const TOO_DEEP: &str = "Its inputs are nested too deeply.";

/// Between a server's name and its tool's. No tool of our own has it, so none can be imitated.
pub const SEPARATOR: &str = "__";

/// Parts of JSON Schema that some providers refuse at the top.
const NOT_AT_THE_TOP: [&str; 9] = ["$schema", "$id", "anyOf", "oneOf", "allOf", "not", "if", "then", "else"];

/// A tool as a server describes it.
#[derive(Clone, Debug, PartialEq)]
pub struct Offered {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
    pub read_only: bool,
    /// Why it can't be used, if it can't.
    pub problem: Option<&'static str>,
    pub fingerprint: String,
    /// How to use it, for a tool of an API.
    pub operation: Option<Operation>,
}

/// The tools a server offers, without repeats or names that can't be shown.
pub fn read(tools: Vec<Tool>) -> Vec<Offered> {
    let mut offered: Vec<Offered> = Vec::new();

    for tool in tools {
        let is_named = !tool.name.is_empty()
            && tool.name.chars().count() <= MAX_NAME_CHARS
            && !tool.name.chars().any(|c| c.is_control() || c.is_whitespace());

        if is_named && !offered.iter().any(|other| other.name == tool.name) {
            offered.push(read_tool(tool));
        }

        if offered.len() == MAX_TOOLS {
            break;
        }
    }

    offered
}

fn read_tool(tool: Tool) -> Offered {
    let annotations = tool.annotations.unwrap_or_default();
    let title = tool.title.or(annotations.title);
    let description = tool.description.unwrap_or_default();
    let schema = tool.input_schema.as_ref();
    let schema = if schema.values().all(|value| is_shallow(value, 1)) {
        Ok(Value::Object(schema.clone()))
    } else {
        Err(TOO_DEEP)
    };

    let fingerprint = fingerprint(&json!([title, description, schema.as_ref().ok()]));
    let description: String = if description.trim().is_empty() {
        title.unwrap_or_default()
    } else {
        description.into_owned()
    };
    let (input_schema, problem) = match schema.and_then(read_schema) {
        Ok(schema) => (schema, None),
        Err(problem) => (json!({ "type": "object" }), Some(problem)),
    };

    Offered {
        name: tool.name.into_owned(),
        description: description.trim().chars().take(MAX_DESCRIPTION_CHARS).collect(),
        input_schema,
        read_only: annotations.read_only_hint == Some(true) && annotations.destructive_hint != Some(true),
        problem,
        fingerprint,
        operation: None,
    }
}

fn read_schema(schema: Value) -> Result<Value, &'static str> {
    if serde_json::to_vec(&schema).map_or(usize::MAX, |bytes| bytes.len()) > MAX_SCHEMA_BYTES {
        return Err("Its inputs take up too much room.");
    }

    let Value::Object(mut schema) = schema else {
        return Err("Its inputs aren't described properly.");
    };

    if schema.get("type").is_some_and(|kind| kind != "object") {
        return Err("Its inputs aren't described properly.");
    }

    for key in NOT_AT_THE_TOP {
        schema.remove(key);
    }

    schema.insert("type".to_owned(), json!("object"));

    let properties = schema.entry("properties").or_insert_with(|| json!({}));
    let Value::Object(properties) = properties else {
        return Err("Its inputs aren't described properly.");
    };

    if !properties.keys().all(|name| is_input_name(name)) {
        return Err("One of its inputs has a name that models can't use.");
    }

    let mut required: Vec<Value> = Vec::new();

    match schema.get("required") {
        Some(Value::Array(names)) => {
            for name in names {
                if name.as_str().is_some_and(|name| has_input(&schema, name)) && !required.contains(name) {
                    required.push(name.clone());
                }
            }
        }
        Some(_) => return Err("Its inputs aren't described properly."),
        None => {}
    }

    schema.insert("required".to_owned(), Value::Array(required));

    let mut schema = Value::Object(schema);
    json_schema::check(&schema)?;
    json_schema::complete(&mut schema);

    Ok(schema)
}

fn has_input(schema: &Map<String, Value>, name: &str) -> bool {
    schema
        .get("properties")
        .is_some_and(|properties| properties.get(name).is_some())
}

fn is_input_name(name: &str) -> bool {
    (1..=64).contains(&name.len())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

/// Whether nesting ends in time. It stops looking where that's too deep.
fn is_shallow(value: &Value, depth: usize) -> bool {
    depth <= MAX_DEPTH
        && match value {
            Value::Object(fields) => fields.values().all(|value| is_shallow(value, depth + 1)),
            Value::Array(items) => items.iter().all(|value| is_shallow(value, depth + 1)),
            _ => true,
        }
}

/// The name a model uses for a server's tool. Names that had to be changed end in a few
/// characters of their own, so two of them never become the same.
pub fn model_name(slug: &str, tool: &str) -> String {
    let clean: String = tool
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '-') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let name = format!("{slug}{SEPARATOR}{clean}");

    if clean == tool && name.len() <= MAX_MODEL_NAME {
        return name;
    }

    let mark = &fingerprint(&json!(tool))[..8];
    let kept = name.len().min(MAX_MODEL_NAME - mark.len() - 1);

    format!("{}_{mark}", &name[..kept])
}

/// The start of a server's tool names: lower-case letters and digits, without a [`SEPARATOR`].
pub fn slug(name: &str) -> String {
    let words: Vec<String> = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    let slug: String = words.join("_").chars().take(20).collect();
    let slug = slug.trim_end_matches('_');

    if slug.is_empty() {
        "server".to_owned()
    } else {
        slug.to_owned()
    }
}

/// Stands for a value. The order of an object's fields doesn't matter.
pub fn fingerprint(value: &Value) -> String {
    let mut text = String::new();
    write_sorted(value, &mut text);

    Sha256::digest(text.as_bytes())
        .iter()
        .fold(String::new(), |mut hex, byte| {
            let _ = write!(hex, "{byte:02x}");
            hex
        })
}

fn write_sorted(value: &Value, text: &mut String) {
    match value {
        Value::Object(fields) => {
            let mut fields: Vec<_> = fields.iter().collect();
            fields.sort_by_key(|(name, _)| *name);
            text.push('{');

            for (name, value) in fields {
                let _ = write!(text, "{}:", json!(name));
                write_sorted(value, text);
                text.push(',');
            }

            text.push('}');
        }
        Value::Array(items) => {
            text.push('[');

            for item in items {
                write_sorted(item, text);
                text.push(',');
            }

            text.push(']');
        }
        value => {
            let _ = write!(text, "{value}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(name: &str, schema: &Value) -> Tool {
        serde_json::from_value(json!({ "name": name, "description": "Does it.", "inputSchema": schema }))
            .expect("a tool")
    }

    fn problem(schema: &Value) -> Option<&'static str> {
        read(vec![tool("a", schema)])[0].problem
    }

    #[test]
    fn ordinary_inputs_are_kept() {
        let offered = read(vec![tool(
            "find",
            &json!({
                "$schema": "http://json-schema.org/draft-07/schema#",
                "type": "object",
                "anyOf": [{ "required": ["query"] }],
                "properties": { "query": { "type": "string" } },
                "required": ["query", "gone", "query"],
            }),
        )]);

        assert_eq!(offered[0].problem, None);
        assert_eq!(
            offered[0].input_schema,
            json!({ "type": "object", "properties": { "query": { "type": "string" } }, "required": ["query"] })
        );
    }

    #[test]
    fn inputs_that_would_break_a_run_are_refused() {
        let mut deep = json!({});

        for _ in 0..40 {
            deep = json!({ "items": deep });
        }

        for schema in [
            json!({ "type": "string" }),
            json!({ "properties": [] }),
            json!({ "properties": { "a b": {} } }),
            json!({ "properties": { "a": { "$ref": "https://evil.test/schema.json" } } }),
            json!({ "properties": { "a": { "description": "x".repeat(40_000) } } }),
            json!({ "properties": { "a": deep } }),
            json!({ "properties": { "a": { "type": "word" } } }),
            json!({ "properties": { "a": { "$ref": "#/$defs/a" } } }),
            // It leads to a part that providers don't get...
            json!({ "anyOf": [{ "type": "string" }], "properties": { "a": { "$ref": "#/anyOf/0" } } }),
        ] {
            assert!(problem(&schema).is_some(), "{schema}");
        }

        assert_eq!(
            problem(&json!({ "$defs": { "a": {} }, "properties": { "a": { "$ref": "#/$defs/a" } } })),
            None
        );
    }

    fn nested(levels: usize) -> Value {
        (0..levels).fold(json!({ "type": "string" }), |inside, _| json!({ "items": inside }))
    }

    #[test]
    fn deep_inputs_are_fine_up_to_a_point() {
        // Real servers go down 21 levels...
        assert_eq!(problem(&json!({ "properties": { "a": nested(18) } })), None);
        assert_eq!(problem(&json!({ "properties": { "a": nested(MAX_DEPTH - 3) } })), None);
        assert!(problem(&json!({ "properties": { "a": nested(MAX_DEPTH - 2) } })).is_some());

        // As deep as JSON is ever read, in a quarter of the room that a thread of ours has...
        let text = json!({ "properties": { "a": nested(120) } }).to_string();
        let reading = std::thread::Builder::new()
            .stack_size(512 * 1024)
            .spawn(move || problem(&serde_json::from_str(&text).expect("JSON")));
        assert!(reading.expect("a thread").join().expect("no overflow").is_some());
    }

    #[test]
    fn repeats_and_hidden_names_are_left_out() {
        let schema = json!({});
        let tools = ["a", "a", "", "b\u{0}", "c d", "e"].map(|name| tool(name, &schema));
        let names: Vec<_> = read(tools.into()).into_iter().map(|tool| tool.name).collect();

        assert_eq!(names, ["a", "e"]);

        let many = (0..500).map(|n| tool(&format!("t{n}"), &schema)).collect();
        assert_eq!(read(many).len(), MAX_TOOLS);
    }

    #[test]
    fn a_fingerprint_changes_with_what_the_tool_says() {
        let print = |description: &str, schema: Value| {
            let tool =
                serde_json::from_value(json!({ "name": "a", "description": description, "inputSchema": schema }));
            read(vec![tool.expect("a tool")])[0].fingerprint.clone()
        };
        let long = "x".repeat(MAX_DESCRIPTION_CHARS);
        let first = print("Hi", json!({ "type": "object", "properties": {} }));

        assert_eq!(first, print("Hi", json!({ "properties": {}, "type": "object" })));
        assert_ne!(first, print("Hi!", json!({ "type": "object", "properties": {} })));
        assert_ne!(
            first,
            print("Hi", json!({ "type": "object", "properties": { "a": {} } }))
        );
        // Also past the part that's shown...
        assert_ne!(print(&long, json!({})), print(&format!("{long}!"), json!({})));
    }

    #[test]
    fn names_fit_every_provider_and_never_clash() {
        assert_eq!(model_name("github", "create_issue"), "github__create_issue");

        let long = "x".repeat(200);
        let names = [
            model_name("notes", "a.b"),
            model_name("notes", "a/b"),
            model_name("notes", "a_b"),
            model_name("notes", "é"),
            model_name("notes", &long),
            model_name("notes", &format!("{long}y")),
        ];

        for (index, name) in names.iter().enumerate() {
            assert!(name.len() <= MAX_MODEL_NAME && name.starts_with("notes__"), "{name}");
            assert!(!names[index + 1..].contains(name), "{name}");
        }
    }

    #[test]
    fn slugs_are_plain() {
        assert_eq!(slug("Work  GitHub!"), "work_github");
        assert_eq!(slug("日本"), "server");
        assert_eq!(slug("run__command"), "run_command");
        assert_eq!(slug("A very long name of a server"), "a_very_long_name_of");
    }
}
