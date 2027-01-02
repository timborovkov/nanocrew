//! Answers that a nano lays out in the chat: cards, comparisons, a few figures with a chart.
//!
//! A nano writes a flat list of components, as in A2UI. It's checked and kept as a tree, which the browser draws.
//! Wherever there's only text, `in_words` says the same.

use std::collections::{HashMap, HashSet};

use laravel::ai::ToolOutput;
use laravel::db;
use laravel::model::create;
use serde::Serialize;
use serde_json::{Value, json};
use url::Url;

use crate::actions::messaging::written::escaped;
use crate::actions::pages::{MAX_PICTURES, in_one_line};
use crate::actions::transcripts::Entry;
use crate::actions::{pictures, places};
use crate::models::{
    Card, ChartKind, Component, Icon, Layout, LayoutPicture, Nano, NewBlock, Part, Run, Series, Variant,
};
use crate::services::sandbox::Sandbox;

pub const TOOL: &str = "show_layout";

const MAX_DEPTH: usize = 8;
const MAX_PARTS: usize = 150;
const MAX_BYTES: usize = 60_000;
const MAX_IN_A_RUN: u64 = 10;
/// How many things to fix a nano hears of at once.
const MAX_WRONG: usize = 6;
const ROOT: &str = "root";

/// What a page needs to draw one.
#[derive(Clone, Debug, Serialize)]
pub struct Shown {
    id: u64,
    root: Part,
}

/// A layout that was saved, and the pictures it shows without.
pub struct Saved {
    pub id: u64,
    pub missing: Vec<String>,
}

/// The layout that a call showed, if it did.
pub fn shown_in(tool: &str, output: &ToolOutput) -> Option<u64> {
    match output {
        ToolOutput::Json(output) if tool == TOOL => output["layout"].as_u64(),
        _ => None,
    }
}

/// A layout as one tree, or what to fix, for the nano.
pub fn read(layout: Value) -> Result<Part, String> {
    // Some models write the list as text...
    let layout = match &layout {
        Value::String(text) => serde_json::from_str(text).unwrap_or(layout),
        _ => layout,
    };

    if layout.to_string().len() > MAX_BYTES {
        return Err("It's too large. Show less, or make a page of it.".to_owned());
    }

    let Value::Array(parts) = layout else {
        return Err("`layout` has to be a list of components.".to_owned());
    };

    if parts.len() > MAX_PARTS {
        return Err(format!(
            "It has {} components, and {MAX_PARTS} is the most. Show less, or make a page of it.",
            parts.len()
        ));
    }

    let mut wrong = Vec::new();
    let mut known = HashMap::new();

    for (index, part) in parts.into_iter().enumerate() {
        match read_one(part) {
            Ok((id, _)) if known.contains_key(&id) => wrong.push(format!("The id \"{id}\" is there twice.")),
            Ok((id, component)) => {
                known.insert(id, component);
            }
            Err(reason) => wrong.push(format!("Component {}: {reason}", index + 1)),
        }
    }

    // With one of them missing, whatever it holds would seem to be wrong too...
    if !wrong.is_empty() {
        return Err(said(wrong));
    }

    let mut tree = Tree {
        known,
        used: HashSet::new(),
        wrong,
    };
    let root = tree.build(ROOT.to_owned(), 1);

    if tree.wrong.is_empty() {
        let mut lost: Vec<_> = tree.known.keys().collect();
        lost.sort_unstable();
        tree.wrong.extend(
            lost.iter()
                .map(|id| format!("\"{id}\" isn't inside any other component.")),
        );
    }

    let (Some(mut root), true) = (root, tree.wrong.is_empty()) else {
        return Err(said(tree.wrong));
    };
    let mut pictures = HashSet::new();
    root.each_picture(&mut |path, _| {
        pictures.insert(path.to_owned());
    });

    if pictures.len() > MAX_PICTURES {
        return Err(format!("It can hold up to {MAX_PICTURES} pictures."));
    }

    if pictures.is_empty() && in_words(&mut root).is_empty() {
        return Err("There's nothing in it.".to_owned());
    }

    Ok(root)
}

fn said(mut wrong: Vec<String>) -> String {
    wrong.truncate(MAX_WRONG);
    wrong.join(" ")
}

/// One component with its ID, still naming those in it by theirs.
fn read_one(mut part: Value) -> Result<(String, Component<String>), String> {
    let fields = part.as_object_mut().ok_or("It has to be an object.")?;
    let Some(Value::String(id)) = fields.remove("id") else {
        return Err("It needs an `id`, which is text.".to_owned());
    };
    let holds_others = |value: Option<&Value>| match value {
        Some(Value::Array(children)) => children.iter().any(Value::is_object),
        value => value.is_some_and(Value::is_object),
    };

    if holds_others(fields.get("child")) || holds_others(fields.get("children")) {
        return Err(format!(
            "\"{id}\" has to name those in it by their id. Put them in the list themselves."
        ));
    }

    let mut component = serde_json::from_value(part).map_err(|error| format!("\"{id}\": {error}."))?;

    if let Component::Image { picture, .. } = &mut component {
        *picture = None;
    }

    check(&component).map_err(|reason| format!("\"{id}\": {reason}"))?;

    Ok((id, component))
}

fn check(component: &Component<String>) -> Result<(), String> {
    match component {
        Component::Link { url, .. } => {
            let scheme = Url::parse(url).ok().map(|url| url.scheme().to_owned());
            let is_whole = !url.contains(|c: char| c.is_whitespace() || c.is_control() || "<>".contains(c));

            match scheme.as_deref() {
                Some("https" | "http" | "mailto" | "tel") if is_whole => Ok(()),
                _ => Err("`url` has to be a full address that starts with https://, mailto: or tel:.".to_owned()),
            }
        }
        Component::Image { path, .. } if path.contains("://") || path.starts_with("data:") => Err(
            "`path` has to be a picture in your workspace, not an address. Save it there with save_picture first."
                .to_owned(),
        ),
        // Pages have these too, so they have the same limits...
        Component::Table { .. } => check_block(component, "table"),
        Component::Chart { .. } => check_block(component, "chart"),
        Component::Figures { .. } => check_block(component, "cards"),
        _ => Ok(()),
    }
}

fn check_block(component: &Component<String>, kind: &str) -> Result<(), String> {
    let mut block = json!(component);
    block["kind"] = json!(kind);

    if let Component::Figures { figures, .. } = component {
        block["cards"] = json!(figures);
    }

    serde_json::from_value::<NewBlock>(block)
        .map_err(|error| error.to_string())?
        .check()
        .map(|_| ())
}

struct Tree {
    /// Those that nothing has named yet.
    known: HashMap<String, Component<String>>,
    used: HashSet<String>,
    wrong: Vec<String>,
}

impl Tree {
    fn build(&mut self, id: String, depth: usize) -> Option<Part> {
        let Some(component) = self.known.remove(&id) else {
            self.wrong.push(if self.used.contains(&id) {
                format!("\"{id}\" is used more than once.")
            } else {
                format!("There's no component with the id \"{id}\".")
            });

            return None;
        };

        if depth > MAX_DEPTH {
            self.wrong
                .push(format!("\"{id}\" is nested deeper than {MAX_DEPTH}. Make it flatter."));

            return None;
        }

        self.used.insert(id);

        component
            .with(|child| self.build(child, depth + 1))
            .map(|component| Part(Box::new(component)))
    }
}

/// Keep a layout that was read, with its pictures. `nano` is loaded for the chat the run is in. One that can't be had
/// is left out, because the rest still says something.
pub async fn save(nano: &Nano, sandbox: &Sandbox, run_id: u64, mut root: Part) -> laravel::Result<Saved> {
    let mut paths: Vec<String> = Vec::new();
    root.each_picture(&mut |path, _| {
        if !paths.iter().any(|other| other == path) {
            paths.push(path.to_owned());
        }
    });
    let mut drawn = Vec::new();
    let mut missing = Vec::new();

    for path in paths {
        // This takes a while, so it's done before anything is locked...
        let picture = match sandbox.read_file(&nano.sandbox, &path, pictures::MAX_BYTES).await {
            Ok(bytes) => pictures::redraw(bytes).await,
            Err(error) => Err(places::told_in_chat(error)),
        };

        match picture {
            Ok(picture) => drawn.push((path, picture)),
            Err(error) => missing.push(format!("{path}: {}", pictures::why_missing(error))),
        }
    }

    root.each_picture(&mut |path, picture| {
        *picture = drawn
            .iter()
            .position(|(drawn, _)| drawn == path)
            .and_then(|index| u32::try_from(index + 1).ok());
    });

    let layout = db::transaction(async |_tx| {
        let run = Run::find_or_fail(run_id).await?;

        if Layout::query().filter(Layout::run_id.eq(run.id)).count().await? >= MAX_IN_A_RUN {
            return Err(laravel::abort_with(
                422,
                "You showed enough of these for one answer. Write the rest, or make a page of it.",
            ));
        }

        let layout = create!(Layout {
            nano_id: nano.id,
            run_id: run.id,
            group_id: run.group_id,
            root: root,
        })
        .await?;

        for (number, (_, picture)) in (1_u32..).zip(drawn) {
            create!(LayoutPicture {
                layout_id: layout.id,
                number: number,
                media_type: picture.media_type,
                image: picture.bytes,
            })
            .await?;
        }

        Ok(layout)
    })
    .await?;

    Ok(Saved { id: layout.id, missing })
}

/// Add the layouts to the calls that showed them. Whoever sees the chat sees these, as they do the nano's words.
pub async fn fill<'a>(entries: impl IntoIterator<Item = &'a mut Entry>) -> laravel::Result<()> {
    let mut shown: HashMap<u64, _> = entries
        .into_iter()
        .filter_map(|entry| match entry {
            Entry::Used(tool) => Some((shown_in(&tool.tool, tool.output.as_ref()?)?, tool)),
            _ => None,
        })
        .collect();

    for layout in find(shown.keys().copied().collect()).await? {
        if let Some(tool) = shown.remove(&layout.id) {
            tool.layout = Some(Shown {
                id: layout.id,
                root: layout.root.0,
            });
        }
    }

    Ok(())
}

async fn find(ids: Vec<u64>) -> laravel::Result<Vec<Layout>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }

    Layout::query()
        .filter(Layout::id.is_in(ids))
        .order_by(Layout::id.asc())
        .get()
        .await
}

/// What these say, in Markdown, by their ID.
pub async fn said_by(ids: Vec<u64>) -> laravel::Result<HashMap<u64, String>> {
    let layouts = find(ids).await?.into_iter();

    Ok(layouts
        .map(|mut layout| (layout.id, in_words(&mut layout.root.0)))
        .collect())
}

/// What nanos laid out in a group during these runs, by run. The others there only get to read what was said.
pub async fn said_in_group(group_id: u64, run_ids: Vec<u64>) -> laravel::Result<HashMap<u64, String>> {
    let layouts = Layout::query()
        .filter(Layout::group_id.eq(group_id))
        .filter(Layout::run_id.is_in(run_ids))
        .order_by(Layout::id.asc())
        .get()
        .await?;
    let mut said: HashMap<u64, String> = HashMap::new();

    for mut layout in layouts {
        let all = said.entry(layout.run_id).or_default();

        if !all.is_empty() {
            all.push_str("\n\n");
        }

        all.push_str(&in_words(&mut layout.root.0));
    }

    Ok(said)
}

/// A piece of what a layout says.
enum Words {
    /// Goes right below another one.
    Line(String),
    /// Only says something about what comes next to it.
    Sign(&'static str),
    /// Stands by itself.
    Block(String),
}

/// What a layout says, in Markdown, for wherever it can't be drawn. What the nano wrote in it is never Markdown
/// itself.
pub fn in_words(root: &mut Part) -> String {
    let mut words = Vec::new();
    write(root, &mut words);
    let mut text = joined(words);
    let mut pictures = HashSet::new();
    root.each_picture(&mut |_, picture| pictures.extend(*picture));

    if !text.is_empty() && !pictures.is_empty() {
        let note = match pictures.len() {
            1 => "The picture is in Nanocrew.".to_owned(),
            count => format!("The {count} pictures are in Nanocrew."),
        };
        text.push_str(&format!("\n\n{note}"));
    }

    text
}

fn joined(words: Vec<Words>) -> String {
    let mut text = String::new();
    let mut was_line = false;

    for words in words {
        let (words, is_line) = match words {
            Words::Line(line) => (line, true),
            Words::Sign(_) => continue,
            Words::Block(block) => (block, false),
        };

        if words.is_empty() {
            continue;
        }

        if !text.is_empty() {
            // Two spaces end a line within a paragraph...
            text.push_str(if was_line && is_line { "  \n" } else { "\n\n" });
        }

        text.push_str(&words);
        was_line = is_line;
    }

    text
}

fn write(part: &Part, words: &mut Vec<Words>) {
    match &*part.0 {
        Component::Row { children } => words.extend(side_by_side(children)),
        Component::Column { children } | Component::List { children } => {
            for child in children {
                write(child, words);
            }
        }
        Component::Card { child } => {
            let mut card = Vec::new();
            write(child, &mut card);
            words.push(Words::Block(joined(card)));
        }
        Component::Tabs { tabs } => {
            for tab in tabs {
                let mut inside = vec![Words::Line(bold(&tab.title))];
                write(&tab.child, &mut inside);
                words.push(Words::Block(joined(inside)));
            }
        }
        Component::Text { text, variant } => match variant {
            Some(Variant::Heading) => words.push(Words::Line(bold(text))),
            _ => words.extend(text.lines().map(|text| Words::Line(line(text)))),
        },
        // `in_words` counts these...
        Component::Image { .. } => {}
        Component::Icon { name } => words.push(Words::Sign(match name {
            Icon::Star => "★",
            Icon::Check => "✓",
            Icon::Warning => "⚠",
            _ => "",
        })),
        Component::Badge { text, .. } => words.push(Words::Line(line(&in_one_line(text)))),
        Component::Link { text, url } => words.push(Words::Line(format!("[{}](<{url}>)", escaped(&in_one_line(text))))),
        Component::Table { title, columns, rows } => {
            words.extend(title.as_deref().map(|title| Words::Block(bold(title))));
            words.push(Words::Block(table(
                columns,
                rows.iter().map(|row| row.iter().map(String::as_str).collect()),
            )));
        }
        Component::Chart {
            title,
            chart,
            unit,
            labels,
            series,
        } => {
            words.extend(title.as_deref().map(|title| Words::Block(bold(title))));
            words.push(Words::Block(numbers(*chart, unit.as_deref(), labels, series)));
        }
        Component::Figures { title, figures } => {
            words.extend(title.as_deref().map(|title| Words::Line(bold(title))));
            words.extend(figures.iter().map(|figure| Words::Line(headline(figure))));
        }
    }
}

/// What's in a row is one line, unless something in it needs more.
fn side_by_side(children: &[Part]) -> Vec<Words> {
    let mut row = Vec::new();

    for child in children {
        write(child, &mut row);
    }

    if row.iter().any(|words| matches!(words, Words::Block(_))) {
        return row;
    }

    let mut line = String::new();
    let mut after_sign = true;

    for words in &row {
        let (text, is_sign) = match words {
            Words::Line(text) | Words::Block(text) => (text.as_str(), false),
            Words::Sign(sign) => (*sign, true),
        };

        if text.is_empty() {
            continue;
        }

        if !line.is_empty() {
            line.push_str(if after_sign { " " } else { " · " });
        }

        line.push_str(text);
        after_sign = is_sign;
    }

    vec![Words::Line(line)]
}

/// One line, with nothing in it that Markdown would take for its own.
fn line(text: &str) -> String {
    let text = escaped(text.trim());
    let digits = text.chars().take_while(char::is_ascii_digit).count();

    let mut after = text[digits..].chars();

    // These only mean something at the start, and a number only before a space...
    match after.next() {
        Some('.' | ')') if digits > 0 && after.next().is_none_or(char::is_whitespace) => {
            format!("{}\\{}", &text[..digits], &text[digits..])
        }
        Some('#' | '>' | '+' | '-' | '=' | '|' | '~') if digits == 0 => format!("\\{text}"),
        _ => text,
    }
}

fn bold(text: &str) -> String {
    match escaped(&in_one_line(text)) {
        text if text.is_empty() => text,
        text => format!("**{text}**"),
    }
}

fn headline(Card { label, value, note, .. }: &Card) -> String {
    let note = note
        .as_deref()
        .filter(|note| !note.trim().is_empty())
        .map(|note| format!(" ({})", escaped(&in_one_line(note))))
        .unwrap_or_default();

    format!(
        "**{}:** {}{note}",
        escaped(&in_one_line(label)),
        escaped(&in_one_line(value))
    )
}

fn table<'a>(columns: &'a [String], rows: impl Iterator<Item = Vec<&'a str>>) -> String {
    let row = |cells: Vec<&str>| {
        let cells: Vec<_> = cells
            .into_iter()
            .map(|cell| escaped(&in_one_line(cell)).replace('|', "\\|"))
            .collect();

        format!("| {} |", cells.join(" | "))
    };
    let mut lines = vec![
        row(columns.iter().map(String::as_str).collect()),
        format!("|{}", " --- |".repeat(columns.len())),
    ];
    lines.extend(rows.map(row));

    lines.join("\n")
}

/// The numbers of a chart, as a table.
fn numbers(chart: ChartKind, unit: Option<&str>, labels: &[String], series: &[Series]) -> String {
    let unit = unit.map(|unit| format!(" ({unit})")).unwrap_or_default();
    let first = if chart == ChartKind::Share { "Part" } else { "" };
    let columns: Vec<_> = std::iter::once(first.to_owned())
        .chain(series.iter().map(|series| format!("{}{unit}", series.name)))
        .collect();
    let rows: Vec<Vec<String>> = labels
        .iter()
        .enumerate()
        .map(|(index, label)| {
            let values = series.iter().map(|series| {
                let value = series.values.get(index).copied().flatten();

                value.map_or_else(|| "–".to_owned(), |value| value.to_string())
            });

            std::iter::once(label.clone()).chain(values).collect()
        })
        .collect();

    table(
        &columns,
        rows.iter().map(|row| row.iter().map(String::as_str).collect()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrong(layout: Value) -> String {
        read(layout).expect_err("it's wrong")
    }

    fn words(layout: Value) -> String {
        in_words(&mut read(layout).expect("a layout"))
    }

    #[test]
    fn a_flat_list_becomes_a_tree() {
        let list = json!([
            { "id": "root", "component": "Card", "child": "a" },
            { "id": "a", "component": "Row", "children": ["b"] },
            { "id": "b", "component": "Text", "text": "Hi", "variant": null },
        ]);
        let tree = read(list.clone()).expect("a layout");

        assert_eq!(
            json!(tree),
            json!({ "component": "Card", "child": { "component": "Row", "children": [
                { "component": "Text", "text": "Hi", "variant": null }
            ] } })
        );
        assert_eq!(read(json!(list.to_string())), Ok(tree), "also when it's sent as text");
    }

    #[test]
    fn what_is_wrong_is_said() {
        let text = |id: &str| json!({ "id": id, "component": "Text", "text": "x" });
        let root = |part: Value| {
            let mut part = part;
            part["id"] = json!("root");
            json!([part])
        };
        let nested = |depth: usize| {
            let mut parts: Vec<_> = (0..depth)
                .map(|at| json!({ "id": at.to_string(), "component": "Card", "child": (at + 1).to_string() }))
                .collect();
            parts[0]["id"] = json!("root");
            parts.push(text(&depth.to_string()));
            json!(parts)
        };
        let many: Vec<_> = (0..=MAX_PARTS).map(|at| text(&at.to_string())).collect();

        assert!(read(nested(MAX_DEPTH - 1)).is_ok());

        for (layout, reason) in [
            (json!({}), "a list"),
            (json!("[{"), "a list"),
            (json!([1]), "an object"),
            (json!([]), "no component with the id \"root\""),
            (json!([{ "component": "Text", "text": "x" }]), "needs an `id`"),
            (json!([text("a")]), "no component with the id \"root\""),
            (json!([text("root"), text("root")]), "there twice"),
            (json!([text("root"), text("b")]), "\"b\" isn't inside"),
            (root(json!({ "component": "Card", "child": "root" })), "more than once"),
            (
                root(json!({ "component": "Card", "child": "x" })),
                "no component with the id \"x\"",
            ),
            (
                root(json!({ "component": "Card", "child": { "component": "Text" } })),
                "by their id",
            ),
            (
                root(json!({ "component": "Button", "text": "x" })),
                "unknown variant `Button`",
            ),
            (root(json!({ "component": "Text" })), "missing field `text`"),
            (
                root(json!({ "component": "Text", "text": "x", "onclick": "x" })),
                "unknown field `onclick`",
            ),
            (root(json!({ "component": "Column", "children": [] })), "nothing in it"),
            (
                root(json!({ "component": "Image", "path": "https://a.test/a.png", "description": "a" })),
                "in your workspace",
            ),
            (
                root(json!({ "component": "Link", "text": "a", "url": "javascript:alert(1)" })),
                "full address",
            ),
            (
                root(json!({ "component": "Link", "text": "a", "url": "https://a.test/> [b](c" })),
                "full address",
            ),
            (
                root(json!({ "component": "Table", "columns": ["a"], "rows": [["1", "2"]] })),
                "2 cells",
            ),
            (root(json!({ "component": "Figures", "figures": [] })), "missing"),
            (
                root(json!({ "component": "Text", "text": "x".repeat(MAX_BYTES) })),
                "too large",
            ),
            (nested(MAX_DEPTH), "deeper than"),
            (json!(many), "is the most"),
        ] {
            let said = wrong(layout);
            assert!(said.contains(reason), "{reason}: {said}");
        }
    }

    #[test]
    fn a_nano_cannot_name_a_picture_that_was_kept() {
        let layout = json!([{ "id": "root", "component": "Image", "path": "a.png", "description": "a", "picture": 7 }]);
        let mut root = read(layout).expect("a layout");

        root.each_picture(&mut |_, picture| assert_eq!(*picture, None));
    }

    #[test]
    fn it_says_the_same_in_words() {
        let places = words(json!([
            { "id": "root", "component": "List", "children": ["a", "b"] },
            { "id": "a", "component": "Card", "child": "c" },
            { "id": "c", "component": "Column", "children": ["d", "e", "h", "i"] },
            { "id": "d", "component": "Text", "text": "Kahvila *Lumo*", "variant": "heading" },
            { "id": "e", "component": "Row", "children": ["f", "g", "j"] },
            { "id": "f", "component": "Icon", "name": "star" },
            { "id": "g", "component": "Text", "text": "4.7" },
            { "id": "j", "component": "Badge", "text": "Open\n# now" },
            { "id": "h", "component": "Text", "text": "- Satamakatu 3\n1. floor", "variant": "caption" },
            { "id": "i", "component": "Link", "text": "Site", "url": "https://lumo.test/" },
            { "id": "b", "component": "Card", "child": "k" },
            { "id": "k", "component": "Text", "text": "Tori 12" },
        ]));

        assert_eq!(
            places,
            "**Kahvila \\*Lumo\\***  \n★ 4.7 · Open # now  \n\\- Satamakatu 3  \n1\\. floor  \n[Site](<https://lumo.test/>)\n\nTori 12"
        );

        let figures = words(json!([
            { "id": "root", "component": "Column", "children": ["a", "b", "c"] },
            { "id": "a", "component": "Figures", "figures": [{ "label": "Orders", "value": "912", "note": "up" }] },
            { "id": "b", "component": "Chart", "title": "Revenue", "chart": "bar", "unit": "€",
              "labels": ["Nov", "Dec"], "series": [{ "name": "Shop", "values": [31600, null] }] },
            { "id": "c", "component": "Table", "columns": ["A|B"], "rows": [["x\ny"]] },
        ]));

        assert_eq!(
            figures,
            "**Orders:** 912 (up)\n\n**Revenue**\n\n|  | Shop (€) |\n| --- | --- |\n| Nov | 31600 |\n| Dec | – |\n\n\
             | A\\|B |\n| --- |\n| x y |"
        );
    }
}
