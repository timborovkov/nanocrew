//! Turns the schemas of a description into ones models can take, with only what a tool needs.

use std::collections::{HashMap, HashSet};

use serde_json::{Map, Value, json};

use super::document::Document;
use super::steps::took;

/// Room for the shapes a tool's inputs refer to. A tool may take 32 KB in all.
const MAX_BYTES: usize = 20 * 1024;
/// Room for the inputs themselves. It's more than a tool may take, because this only estimates.
const MAX_DIRECT_BYTES: usize = 40 * 1024;
/// What may be read for one tool, with everything that turned out to have no room.
const MAX_EFFORT: usize = 400 * 1024;
/// What a schema or a field takes at least, as in `"":{}`.
const SMALLEST: usize = 5;
const MAX_DEPTH: usize = 20;
const MAX_TEXT_CHARS: usize = 400;

/// What's kept of a schema, by name. The rest is for documentation, or for other kinds of clients.
const KEPT: [&str; 32] = [
    "$ref",
    "additionalProperties",
    "allOf",
    "anyOf",
    "const",
    "default",
    "description",
    "enum",
    "exclusiveMaximum",
    "exclusiveMinimum",
    "format",
    "items",
    "maxItems",
    "maxLength",
    "maxProperties",
    "maximum",
    "minItems",
    "minLength",
    "minProperties",
    "minimum",
    "multipleOf",
    "not",
    "nullable",
    "oneOf",
    "pattern",
    "patternProperties",
    "prefixItems",
    "properties",
    "required",
    "title",
    "type",
    "uniqueItems",
];

/// The schemas one tool needs. Those they refer to are kept once each, so a loop is only a loop.
///
/// Many operations can share something huge, so it stops as soon as what it keeps is too much. A
/// document of a few megabytes would otherwise make many gigabytes of work.
pub struct Shapes<'a> {
    document: &'a Document,
    /// Where each is in the document, and what it's called here.
    named: Vec<(String, String)>,
    /// The same names, by where they are.
    known: HashMap<String, String>,
    names: Names,
    /// How many bytes what's being read may still keep.
    room: usize,
    /// How much may still be looked at for this tool.
    effort: usize,
    is_full: bool,
}

impl<'a> Shapes<'a> {
    pub fn new(document: &'a Document) -> Self {
        Self {
            document,
            named: Vec::new(),
            known: HashMap::new(),
            names: Names::default(),
            room: MAX_DIRECT_BYTES,
            effort: MAX_EFFORT,
            is_full: false,
        }
    }

    /// The schema as a tool can have it.
    pub fn read(&mut self, schema: &Value) -> Value {
        self.read_at(schema, 0)
    }

    /// Whether there was more than a tool has room for, so what was read isn't all of it.
    pub fn is_full(&self) -> bool {
        self.is_full
    }

    /// Everything that was referred to, the nearest first. What there's no room for may be anything.
    pub fn finish(mut self) -> Map<String, Value> {
        let mut found = Map::new();
        let mut room = MAX_BYTES;
        let mut next = 0;

        while let Some((place, name)) = self.named.get(next).cloned() {
            let known = self.named.len();
            self.room = room;
            self.is_full = false;
            let schema = self
                .document
                .follow(&place)
                .map_or_else(|| json!({}), |schema| self.read(schema));
            let bytes = if self.is_full {
                usize::MAX
            } else {
                schema.to_string().len()
            };

            if bytes <= room {
                room -= bytes;
                found.insert(name, schema);
            } else {
                for (place, _) in self.named.drain(known..) {
                    self.known.remove(&place);
                }

                found.insert(name, json!({}));
            }

            next += 1;
        }

        found
    }

    /// Take room for this many bytes, or say that there's none left.
    fn takes(&mut self, bytes: usize) -> bool {
        self.is_full |= bytes > self.room || !self.looks_at(bytes);
        self.room = self.room.saturating_sub(bytes);

        !self.is_full
    }

    fn looks_at(&mut self, bytes: usize) -> bool {
        self.is_full |= bytes > self.effort || !self.document.looks_at(bytes);
        self.effort = self.effort.saturating_sub(bytes);

        !self.is_full
    }

    /// A value as it is, if there's room for it.
    fn copy(&mut self, value: &Value) -> Option<Value> {
        self.has_room_for(value).then(|| value.clone())
    }

    fn has_room_for(&mut self, value: &Value) -> bool {
        took(1);

        match value {
            Value::String(text) => {
                let fits = self.takes(text.len());
                took(if fits { text.len() } else { 0 });

                fits
            }
            Value::Array(values) => values.iter().all(|value| self.takes(1) && self.has_room_for(value)),
            Value::Object(fields) => fields
                .iter()
                .all(|(name, value)| self.takes(name.len() + SMALLEST) && self.has_room_for(value)),
            _ => self.takes(1),
        }
    }

    fn read_at(&mut self, schema: &Value, depth: usize) -> Value {
        let Value::Object(fields) = schema else {
            return if schema.is_boolean() { schema.clone() } else { json!({}) };
        };

        if depth > MAX_DEPTH || !self.takes(2) {
            return json!({});
        }

        if let Some(reference) = fields.get("$ref").and_then(Value::as_str) {
            let mut read = Map::new();

            if self.takes(reference.len()) {
                read.insert("$ref".to_owned(), json!(self.name(reference)));
            }

            if let Some(text) = fields.get("description").and_then(Value::as_str) {
                read.insert("description".to_owned(), json!(self.shorten(text)));
            }

            return Value::Object(read);
        }

        let mut read = Map::new();

        for keyword in kept_of(fields) {
            if let Some(value) = fields.get(keyword)
                && let Some(value) = self.read_keyword(keyword, value, depth, fields)
            {
                read.insert(keyword.to_owned(), value);
            }
        }

        modernise(&mut read);

        Value::Object(read)
    }

    fn read_keyword(
        &mut self,
        keyword: &str,
        value: &Value,
        depth: usize,
        fields: &Map<String, Value>,
    ) -> Option<Value> {
        // The ones the API fills in by itself are only for answers...
        let is_for_answers = |name: &str| {
            let property = fields.get("properties").and_then(|properties| properties.get(name));
            property.is_some_and(|property| property["readOnly"] == Value::Bool(true))
        };

        match (keyword, value) {
            ("properties" | "patternProperties", Value::Object(parts)) => {
                let mut read = Map::new();

                for (name, part) in parts {
                    if keyword == "properties" && part["readOnly"] == Value::Bool(true) {
                        self.looks_at(name.len() + SMALLEST);
                    } else if self.takes(name.len()) {
                        read.insert(name.clone(), self.read_at(part, depth + 1));
                    }

                    if self.is_full {
                        break;
                    }
                }

                Some(Value::Object(read))
            }
            ("anyOf" | "oneOf" | "allOf" | "prefixItems", Value::Array(parts)) if !parts.is_empty() => {
                let mut read = Vec::new();

                for part in parts {
                    if !self.takes(1) {
                        break;
                    }

                    read.push(self.read_at(part, depth + 1));
                }

                Some(Value::Array(read))
            }
            ("items" | "additionalProperties" | "not", value) => Some(self.read_at(value, depth + 1)),
            ("description" | "title", Value::String(text)) => Some(json!(self.shorten(text))),
            ("required" | "enum", Value::Array(values)) => {
                let mut seen = HashSet::new();
                let mut kept = Vec::new();

                for value in values {
                    let Some(copy) = self.takes(1).then(|| self.copy(value)).flatten() else {
                        break;
                    };
                    let is_name = value.as_str().is_some_and(|name| !is_for_answers(name));

                    if (keyword == "enum" || is_name) && seen.insert(value) {
                        kept.push(copy);
                    }
                }

                // Nothing is required any more, or it was never a list of anything...
                (!kept.is_empty()).then_some(Value::Array(kept))
            }
            // Names from other languages, such as `file`...
            ("type", Value::String(name)) => is_type(name).then(|| value.clone()),
            (
                "properties" | "patternProperties" | "anyOf" | "oneOf" | "allOf" | "prefixItems" | "description"
                | "title" | "required" | "enum",
                _,
            ) => None,
            _ => self.copy(value),
        }
    }

    fn shorten(&mut self, text: &str) -> String {
        let text = shorten(text, MAX_TEXT_CHARS);
        self.takes(text.len());

        text
    }

    /// What a schema elsewhere in the document is called here.
    fn name(&mut self, reference: &str) -> String {
        // One in another file is never fetched. The check of a tool's inputs then says so...
        if !reference.starts_with('#') {
            return reference.to_owned();
        }

        if let Some(name) = self.known.get(reference) {
            return format!("#/$defs/{name}");
        }

        let last = reference.rsplit('/').next().unwrap_or_default();
        let clean: String = last
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .take(60)
            .collect();
        let name = self.names.add(&clean);
        self.named.push((reference.to_owned(), name.clone()));
        self.known.insert(reference.to_owned(), name.clone());

        format!("#/$defs/{name}")
    }
}

/// Names that are all different. The second of a kind gets a 2 behind it, and so on.
#[derive(Default)]
pub struct Names(HashMap<String, usize>);

impl Names {
    pub fn add(&mut self, name: &str) -> String {
        let Some(last) = self.0.get(name) else {
            self.0.insert(name.to_owned(), 1);

            return name.to_owned();
        };
        let mut number = last + 1;
        let mut numbered = format!("{name}_{number}");

        while self.0.contains_key(&numbered) {
            took(1);
            number += 1;
            numbered = format!("{name}_{number}");
        }

        // Kept with the name, so nobody counts from the start again...
        self.0.insert(name.to_owned(), number);
        self.0.insert(numbered.clone(), 1);

        numbered
    }
}

/// What a schema has of [`KEPT`], in that order.
fn kept_of(fields: &Map<String, Value>) -> Vec<&'static str> {
    // Most have a few, and countless ones have none...
    let looked_for = fields.len().min(KEPT.len());
    took(1 + looked_for);

    if looked_for == KEPT.len() {
        return KEPT.to_vec();
    }

    let mut kept: Vec<_> = fields
        .keys()
        .filter_map(|name| Some(KEPT[KEPT.binary_search(&name.as_str()).ok()?]))
        .collect();
    kept.sort_unstable();

    kept
}

/// Write what OpenAPI 3.0 has words of its own for the way newer ones do.
fn modernise(schema: &mut Map<String, Value>) {
    for (limit, flag) in [("minimum", "exclusiveMinimum"), ("maximum", "exclusiveMaximum")] {
        if let Some(Value::Bool(excluded)) = schema.get(flag).cloned() {
            schema.remove(flag);

            if excluded && let Some(value) = schema.remove(limit) {
                schema.insert(flag.to_owned(), value);
            }
        }
    }

    if schema.remove("nullable") == Some(json!(true)) {
        if let Some(Value::String(name)) = schema.get("type").cloned() {
            schema.insert("type".to_owned(), json!([name, "null"]));
        }

        if let Some(Value::Array(values)) = schema.get_mut("enum")
            && !values.contains(&Value::Null)
        {
            values.push(Value::Null);
        }
    }
}

fn is_type(name: &str) -> bool {
    ["array", "boolean", "integer", "null", "number", "object", "string"].contains(&name)
}

/// The start of a text. What's behind it isn't even looked at, however long it is.
pub fn shorten(text: &str, limit: usize) -> String {
    let start = text.char_indices().nth(limit * 2).map_or(text, |(end, _)| &text[..end]);
    took(start.len());
    let text = start.trim();

    match text.char_indices().nth(limit) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::mcp::json_schema;

    fn tool(document: &Value, schema: &Value) -> Value {
        let document = Document::new(document.clone());
        let mut shapes = Shapes::new(&document);
        let body = shapes.read(schema);
        let defs = shapes.finish();

        json!({ "type": "object", "properties": { "body": body }, "$defs": defs })
    }

    #[test]
    fn whats_kept_can_be_found() {
        assert!(KEPT.is_sorted());

        let few = json!({ "type": 1, "x-a": 1, "$ref": 1 });
        assert_eq!(kept_of(few.as_object().expect("fields")), ["$ref", "type"]);
    }

    #[test]
    fn a_loop_is_kept_as_one() {
        let document = json!({ "components": { "schemas": {
            "Tree": { "type": "object", "properties": { "children": { "type": "array", "items": { "$ref": "#/components/schemas/Tree" } } } },
            "a/b": { "$ref": "#/components/schemas/Tree" },
            "Endless": { "$ref": "#/components/schemas/Endless" },
        } } });
        let read = tool(&document, &json!({ "$ref": "#/components/schemas/a~1b" }));

        assert_eq!(read["properties"]["body"], json!({ "$ref": "#/$defs/a_1b" }));
        assert_eq!(
            read["$defs"]["Tree"]["properties"]["children"]["items"],
            json!({ "$ref": "#/$defs/Tree" })
        );
        assert_eq!(json_schema::check(&read), Ok(()));

        for reference in ["#/components/schemas/Endless", "#/components/schemas/Missing", "#"] {
            let read = tool(&document, &json!({ "$ref": reference }));
            assert_eq!(json_schema::check(&read), Ok(()), "{reference}");
        }

        let elsewhere = tool(&document, &json!({ "$ref": "https://evil.test/x.json" }));
        assert!(json_schema::check(&elsewhere).is_err());
    }

    #[test]
    fn shapes_only_take_the_room_there_is() {
        let mut schemas = Map::new();

        for index in 0..500 {
            let next = |step: usize| json!({ "$ref": format!("#/components/schemas/S{}", (index * 2 + step) % 500) });
            schemas.insert(
                format!("S{index}"),
                json!({ "description": "x".repeat(5000), "properties": { "a": next(1), "b": next(2) } }),
            );
        }

        let document = json!({ "components": { "schemas": schemas } });
        let read = tool(&document, &json!({ "$ref": "#/components/schemas/S0" }));

        assert!(read.to_string().len() < 32 * 1024);
        assert_eq!(json_schema::check(&read), Ok(()));
    }

    #[test]
    fn older_ways_of_writing_are_brought_up_to_date() {
        let read = tool(
            &json!({}),
            &json!({
                "type": "object",
                "required": ["id", "age", "age"],
                "x-internal": { "secret": 1 },
                "example": { "type": "nonsense" },
                "discriminator": { "propertyName": "age" },
                "properties": {
                    "id": { "type": "string", "readOnly": true },
                    "age": { "type": "integer", "minimum": 0, "exclusiveMinimum": true, "nullable": true },
                    "file": { "type": "file", "enum": [] },
                    "kind": { "type": "string", "enum": ["a", "a", "b"], "nullable": true, "maximum": 3, "exclusiveMaximum": false },
                },
            }),
        );

        assert_eq!(
            read["properties"]["body"],
            json!({
                "type": "object",
                "required": ["age"],
                "properties": {
                    "age": { "type": ["integer", "null"], "exclusiveMinimum": 0 },
                    "file": {},
                    "kind": { "type": ["string", "null"], "enum": ["a", "b", null], "maximum": 3 },
                },
            })
        );
        assert_eq!(json_schema::check(&read), Ok(()));
    }
}
