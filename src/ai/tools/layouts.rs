//! Only for the trial of issue #286, never for main. `LAYOUT_FORMAT` is `a2ui` or `nested`, `LAYOUT_CATALOG` is
//! `short` or `full`, and `LAYOUT_OFFER` is `always` or `lookup`.

use std::collections::{HashMap, HashSet};

use laravel::ai::{self, Schema, ToolContext};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::ai::NanoAgent;
use crate::models::NewBlock;

const MAX_DEPTH: usize = 8;
const MAX_PARTS: usize = 150;
const MAX_SIZE: usize = 60_000;
const ICONS: &[&str] = &[
    "calendar", "check", "clock", "info", "location", "mail", "money", "phone", "star", "warning",
];

pub fn setting(name: &str, or: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| or.to_owned())
}

pub fn is_flat() -> bool {
    setting("LAYOUT_FORMAT", "a2ui") == "a2ui"
}

/// What a component takes: its name, its properties, and which of them it needs.
const CATALOG: [(&str, &[&str], &[&str]); 13] = [
    ("Row", &["children"], &["children"]),
    ("Column", &["children"], &["children"]),
    ("List", &["children"], &["children"]),
    ("Card", &["child"], &["child"]),
    ("Tabs", &["tabs"], &["tabs"]),
    ("Text", &["text", "variant"], &["text"]),
    ("Image", &["path", "description"], &["path", "description"]),
    ("Icon", &["name"], &["name"]),
    ("Badge", &["text", "tone"], &["text"]),
    ("Link", &["text", "url"], &["text", "url"]),
    ("Table", &["title", "columns", "rows"], &["columns", "rows"]),
    (
        "Chart",
        &["title", "chart", "unit", "labels", "series"],
        &["chart", "labels", "series"],
    ),
    ("Figures", &["title", "figures"], &["figures"]),
];

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Layout(pub Value);

impl Schema for Layout {
    fn schema() -> Value {
        if setting("LAYOUT_CATALOG", "short") == "full" {
            full()
        } else {
            short()
        }
    }
}

fn short() -> Value {
    let parts = "Row{children}, Column{children}, List{children}, Card{child}, Tabs{tabs:[{title,child}]}, \
        Text{text,variant?:heading|body|caption}, Image{path,description} (path: a picture in your workspace, never an \
        address), Icon{name:calendar|check|clock|info|location|mail|money|phone|star|warning}, \
        Badge{text,tone?:good|warning|bad}, Link{text,url}, Table{title?,columns:[text],rows:[[text]]}, \
        Chart{title?,chart:bar|line|share,unit?,labels:[text],series:[{name,values:[number]}]}, \
        Figures{title?,figures:[{label,value,note?,tone?}]} (headline figures side by side; value is text)";

    if is_flat() {
        json!({
            "type": "array",
            "items": { "type": "object" },
            "description": format!(
                "A2UI components as a flat list. Each is {{\"id\",\"component\",…its properties}}. One has the id \
                 \"root\". `child` is an id and `children` a list of ids, never components themselves. Each is used \
                 once. Components: {parts}. Example: [{{\"id\":\"root\",\"component\":\"Card\",\"child\":\"c\"}},\
                 {{\"id\":\"c\",\"component\":\"Column\",\"children\":[\"t\"]}},\
                 {{\"id\":\"t\",\"component\":\"Text\",\"text\":\"Hello\"}}]"
            ),
        })
    } else {
        json!({
            "type": "object",
            "description": format!(
                "One component with the others inside it. Each is {{\"component\",…its properties}}. `child` is a \
                 component and `children` a list of components. Components: {parts}. Example: {{\"component\":\"Card\",\
                 \"child\":{{\"component\":\"Column\",\"children\":[{{\"component\":\"Text\",\"text\":\"Hello\"}}]}}}}"
            ),
        })
    }
}

/// The same catalog, with each component spelled out.
fn full() -> Value {
    let flat = is_flat();
    let text = json!({ "type": "string" });
    let texts = json!({ "type": "array", "items": text });
    let one = if flat {
        json!({ "type": "string", "description": "The id of a component." })
    } else {
        json!({ "$ref": "#/$defs/part" })
    };
    let many = json!({ "type": "array", "items": one });
    let tone = json!({ "type": "string", "enum": ["good", "warning", "bad"] });
    let kind = |property: &str, component: &str| match (property, component) {
        ("children", _) => many.clone(),
        ("child", _) => one.clone(),
        ("tabs", _) => {
            json!({ "type": "array", "items": { "type": "object", "properties": { "title": text, "child": one }, "required": ["title", "child"] } })
        }
        ("variant", _) => json!({ "type": "string", "enum": ["heading", "body", "caption"] }),
        ("tone", _) => tone.clone(),
        ("name", _) => json!({ "type": "string", "enum": ICONS }),
        ("path", _) => json!({ "type": "string", "description": "A picture in your workspace, never an address." }),
        ("columns" | "labels", _) => texts.clone(),
        ("rows", _) => json!({ "type": "array", "items": texts }),
        ("chart", _) => json!({ "type": "string", "enum": ["bar", "line", "share"] }),
        ("series", _) => {
            json!({ "type": "array", "items": { "type": "object", "properties": { "name": text, "values": { "type": "array", "items": { "type": "number" } } }, "required": ["name", "values"] } })
        }
        ("figures", _) => {
            json!({ "type": "array", "description": "Headline figures side by side.", "items": { "type": "object", "properties": { "label": text, "value": text, "note": text, "tone": tone }, "required": ["label", "value"] } })
        }
        _ => text.clone(),
    };
    let parts: Vec<_> = CATALOG
        .iter()
        .map(|(name, takes, needs)| {
            let mut properties: Map<String, Value> = takes
                .iter()
                .map(|&property| (property.to_owned(), kind(property, name)))
                .collect();
            properties.insert("component".to_owned(), json!({ "type": "string", "enum": [name] }));
            let mut required = vec!["component"];
            if flat {
                properties.insert("id".to_owned(), text.clone());
                required.push("id");
            }
            required.extend(*needs);
            json!({ "type": "object", "properties": properties, "required": required })
        })
        .collect();

    if flat {
        json!({
            "type": "array",
            "description": "A2UI components as a flat list that point to each other by id. One has the id \"root\". Each is used once.",
            "items": { "anyOf": parts },
        })
    } else {
        // References in a tool's input go by its own root, which a property can't add to...
        short()
    }
}

/// Show your owner an answer laid out in the chat: several things of the same kind as cards, a comparison, or a few
/// figures with a chart. Only where that's easier to take in than words; otherwise just write. They see it right
/// there, so don't say it again. Leave out what you don't know.
#[ai::tool]
pub async fn show_layout(agent: &NanoAgent, call: ToolContext, layout: Layout) -> laravel::Result<Value> {
    agent.check(&call, "show_layout", json!({})).await?;

    match check(&layout.0, is_flat()) {
        Ok(_) => Ok(json!({ "shown": true, "note": "They see it. Add only what it doesn't say, in a line or two." })),
        Err(wrong) => Err(laravel::abort_with(
            422,
            format!("Nothing was shown. Fix this and call it again: {}", wrong.join(" ")),
        )),
    }
}

/// The layout as one tree, or up to six things to fix.
pub fn check(layout: &Value, flat: bool) -> Result<Value, Vec<String>> {
    if layout.to_string().len() > MAX_SIZE {
        return Err(vec!["It's too large.".to_owned()]);
    }

    let tree = if flat { nest(layout) } else { Ok(layout.clone()) }?;
    let (mut wrong, mut count) = (Vec::new(), 0);
    look(&tree, 1, &mut count, &mut wrong);

    if count > MAX_PARTS {
        wrong.push(format!("It has {count} components, and {MAX_PARTS} is the most."));
    }

    wrong.truncate(6);

    if wrong.is_empty() { Ok(tree) } else { Err(wrong) }
}

fn nest(layout: &Value) -> Result<Value, Vec<String>> {
    let Some(parts) = layout.as_array() else {
        return Err(vec!["`layout` has to be a list of components.".to_owned()]);
    };
    let (mut known, mut wrong) = (HashMap::new(), Vec::new());

    for (index, part) in parts.iter().enumerate() {
        match part["id"].as_str() {
            Some(id) if known.insert(id, part).is_some() => wrong.push(format!("The id \"{id}\" is there twice.")),
            Some(_) => {}
            None => wrong.push(format!("Component {} has no `id`.", index + 1)),
        }
    }

    if !known.contains_key("root") {
        wrong.push("No component has the id \"root\".".to_owned());
    }

    if !wrong.is_empty() {
        wrong.truncate(6);
        return Err(wrong);
    }

    let mut used = HashSet::new();
    let tree = build(&json!("root"), &known, &mut used, &mut wrong);

    for id in parts
        .iter()
        .filter_map(|part| part["id"].as_str())
        .filter(|id| !used.contains(*id))
    {
        wrong.push(format!("\"{id}\" isn't inside any other component."));
    }

    wrong.truncate(6);

    if wrong.is_empty() { Ok(tree) } else { Err(wrong) }
}

fn build(id: &Value, known: &HashMap<&str, &Value>, used: &mut HashSet<String>, wrong: &mut Vec<String>) -> Value {
    let Some(id) = id.as_str() else {
        wrong.push("`child` and `children` take ids, not components.".to_owned());
        return Value::Null;
    };
    let Some(&part) = known.get(id) else {
        wrong.push(format!("There's no component \"{id}\"."));
        return Value::Null;
    };
    if !used.insert(id.to_owned()) {
        wrong.push(format!("\"{id}\" is used more than once."));
        return Value::Null;
    }

    let mut part = part.clone();
    if let Some(fields) = part.as_object_mut() {
        fields.remove("id");
    }
    if let Some(child) = part.get("child").cloned() {
        part["child"] = build(&child, known, used, wrong);
    }
    if let Some(children) = part.get("children").and_then(Value::as_array).cloned() {
        part["children"] = children.iter().map(|child| build(child, known, used, wrong)).collect();
    }
    for tab in part.get_mut("tabs").and_then(Value::as_array_mut).into_iter().flatten() {
        let child = tab["child"].clone();
        if tab.is_object() {
            tab["child"] = build(&child, known, used, wrong);
        }
    }

    part
}

fn look(part: &Value, depth: usize, count: &mut usize, wrong: &mut Vec<String>) {
    *count += 1;

    if depth > MAX_DEPTH {
        wrong.push(format!("It's nested deeper than {MAX_DEPTH}."));
        return;
    }
    if part.is_null() {
        return;
    }
    let (Some(fields), Some(name)) = (part.as_object(), part["component"].as_str()) else {
        wrong.push("Every component is an object with a `component`.".to_owned());
        return;
    };
    let Some((_, takes, needs)) = CATALOG.iter().find(|(known, ..)| *known == name) else {
        wrong.push(format!("There's no component called {name}."));
        return;
    };

    for field in fields
        .keys()
        .filter(|field| *field != "component" && !takes.contains(&field.as_str()))
    {
        wrong.push(format!("{name} takes no `{field}`."));
    }
    for need in needs.iter().filter(|need| part.get(**need).is_none_or(Value::is_null)) {
        wrong.push(format!("{name} needs `{need}`."));
    }

    let one_of = |field: &str, options: &[&str], wrong: &mut Vec<String>| {
        if part
            .get(field)
            .is_some_and(|value| !value.as_str().is_some_and(|value| options.contains(&value)))
        {
            wrong.push(format!("`{field}` of {name} is one of {}.", options.join(", ")));
        }
    };
    let is_text = |field: &str, wrong: &mut Vec<String>| {
        if part.get(field).is_some_and(|value| !value.is_string()) {
            wrong.push(format!("`{field}` of {name} has to be text."));
        }
    };

    match name {
        "Row" | "Column" | "List" => match part["children"].as_array() {
            Some(children) => children.iter().for_each(|child| look(child, depth + 1, count, wrong)),
            None if part.get("children").is_some() => wrong.push(format!("`children` of {name} has to be a list.")),
            None => {}
        },
        "Card" if part.get("child").is_some() => look(&part["child"], depth + 1, count, wrong),
        "Tabs" => match part["tabs"].as_array() {
            Some(tabs) => {
                for tab in tabs {
                    if !tab["title"].is_string() {
                        wrong.push("Every tab needs a `title`.".to_owned());
                    }
                    look(&tab["child"], depth + 1, count, wrong);
                }
            }
            None => wrong.push("`tabs` has to be a list.".to_owned()),
        },
        "Text" => {
            is_text("text", wrong);
            one_of("variant", &["heading", "body", "caption"], wrong);
        }
        "Badge" => {
            is_text("text", wrong);
            one_of("tone", &["good", "warning", "bad"], wrong);
        }
        "Icon" => one_of("name", ICONS, wrong),
        "Image" => {
            is_text("description", wrong);
            if part["path"]
                .as_str()
                .is_none_or(|path| path.contains("://") || path.starts_with("data:"))
            {
                wrong.push("`path` of Image has to be a picture in your workspace.".to_owned());
            }
        }
        "Link" => {
            is_text("text", wrong);
            if !part["url"]
                .as_str()
                .is_some_and(|url| url.starts_with("https://") || url.starts_with("http://"))
            {
                wrong.push("`url` of Link has to start with https://.".to_owned());
            }
        }
        // These are what pages have, so their limits count here too...
        "Table" | "Chart" | "Figures" => {
            let mut block = part.clone();
            block["kind"] = json!(match name {
                "Table" => "table",
                "Chart" => "chart",
                _ => "cards",
            });
            if name == "Figures" {
                block["cards"] = part["figures"].clone();
            }
            match serde_json::from_value::<NewBlock>(block) {
                Ok(block) => {
                    if let Err(reason) = block.check() {
                        wrong.push(format!("{name}: {reason}"));
                    }
                }
                Err(error) => wrong.push(format!("{name}: {error}.")),
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_layout_is_drawn_or_says_what_to_fix() {
        let flat = json!([
            { "id": "root", "component": "Card", "child": "a" },
            { "id": "a", "component": "Row", "children": ["b"] },
            { "id": "b", "component": "Text", "text": "Hi" },
        ]);
        let nested = json!({ "component": "Card", "child": { "component": "Row", "children": [{ "component": "Text", "text": "Hi" }] } });
        assert_eq!(check(&flat, true), Ok(nested.clone()));
        assert_eq!(check(&nested, false), Ok(nested));

        for (layout, reason) in [
            (json!([{ "id": "a", "component": "Text", "text": "x" }]), "\"root\""),
            (
                json!([{ "id": "root", "component": "Card", "child": "root" }]),
                "more than once",
            ),
            (
                json!([{ "id": "root", "component": "Card", "child": "x" }]),
                "no component \"x\"",
            ),
            (
                json!([{ "id": "root", "component": "Button", "text": "x" }]),
                "no component called Button",
            ),
            (
                json!([{ "id": "root", "component": "Image", "path": "https://a.test/a.png", "description": "a" }]),
                "in your workspace",
            ),
            (
                json!([{ "id": "root", "component": "Table", "columns": ["a"], "rows": [["1", "2"]] }]),
                "2 cells",
            ),
        ] {
            let wrong = check(&layout, true).expect_err("it's wrong").join(" ");
            assert!(wrong.contains(reason), "{wrong}");
        }
    }
}
