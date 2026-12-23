//! What a nano's call would do to a list, in words. Its owner decides from this, and so does the checking
//! model, because the call itself only has ids.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde_json::{Value, json};

use super::lists::{self, Refused, Titles};
use crate::models::{Field, List, ListChange, Person, Record, Run, YesToList};
use crate::services::approvals::{Standing, records_changed};

/// How many records a nano saves or deletes at once.
pub const AT_ONCE: usize = 50;
/// How many deleted records a message in Telegram names. The app has all of them.
const NAMED: usize = 5;
/// How much of a value that would be replaced is shown. What takes its place is always whole.
const MAX_NOW: usize = 300;
/// How many records the checking model gets with what they say now, and how much of the other titles.
const SEEN_BY_MODEL: usize = 10;
const MAX_TITLE: usize = 60;

const BY_OTHERS: &str = " (written by someone else, or from outside)";

/// The names of a list's fields, by their ids.
pub type Fields = BTreeMap<String, String>;

/// Put a call into words, or say why it can't work, so nobody is asked about it for nothing. Nothing for a
/// call that isn't about a list that's there.
pub async fn of(
    space_id: u64,
    person: Person,
    standing: &Standing,
    tool: &str,
    arguments: &Value,
) -> laravel::Result<Result<Option<ListChange>, String>> {
    if !matches!(tool, "change_list" | "save_records" | "delete_records") {
        return Ok(Ok(None));
    }

    let id = if tool == "change_list" { "id" } else { "list" };
    let Some(id) = arguments[id].as_u64() else {
        return Ok(Ok(None));
    };
    let Some(list) = lists::find(space_id, id).await? else {
        return Ok(Ok(None));
    };

    let wanted = arguments["records"].as_array().map_or(&[][..], Vec::as_slice);
    let known = by_id(&list, wanted).await?;

    if tool != "change_list"
        && let Some(reason) = why_not(&list, wanted, &known)
    {
        return Ok(Err(reason));
    }

    let name = &list.name;
    let from = if list.is_from_others(person.id()) {
        BY_OTHERS
    } else {
        ""
    };
    let changed = records_changed(tool, arguments);
    let added = wanted.len() as u64 - changed.min(wanted.len() as u64);
    let outside = standing.outside || known.values().any(|record| record.is_from_others(person.id()));

    let (title, lines, more) = match tool {
        "delete_records" => (
            format!("Delete {} from “{name}”{from}", count(changed)),
            wanted
                .iter()
                .map(|record| format!("- {}", called(&list, record, &known, person)))
                .collect(),
            "delete more from",
        ),
        "save_records" => (
            match (added, changed) {
                (_, 0) => format!("Add {} to “{name}”{from}", count(added)),
                (0, _) => format!("Change {} in “{name}”{from}", count(changed)),
                _ => format!("Change {} in “{name}”{from}, and add {added}", count(changed)),
            },
            saved(&list, wanted, &known, person).await?,
            "change more in",
        ),
        // The rest of what it says is about fields, by their names...
        _ => (format!("Change the list “{name}”{from}"), Vec::new(), ""),
    };

    Ok(Ok(Some(ListChange {
        title,
        what: lines.join("\n"),
        // Without the list's name, which could change what this says...
        covers: standing.yes_can_cover(tool, arguments, outside).then(|| {
            format!("“Allow for this request” also lets it {more} this list, until it’s done or you write to it again.")
        }),
        list: id,
        fields: fields_of(&list),
        outside,
    })))
}

pub fn fields_of(list: &List) -> Fields {
    let fields = list.fields.0.iter();

    fields.map(|field| (field.id.clone(), field.name.clone())).collect()
}

/// Whether each field still has the name it had on the card. A name could lead to another field by now.
pub fn has_still(list: &List, shown: &Fields) -> Result<(), Refused> {
    let is_same = |(id, name): (&String, &String)| list.field(id).is_some_and(|field| field.name == *name);

    if shown.iter().all(is_same) {
        return Ok(());
    }

    Err(Refused::Other(
        "The list's fields changed since your owner was asked, so nothing was done. Look at it with list_lists, then \
         try again."
            .to_owned(),
    ))
}

/// Why a call that saves or deletes records would fail.
fn why_not(list: &List, wanted: &[Value], known: &HashMap<u64, Record>) -> Option<String> {
    if wanted.is_empty() || wanted.len() > AT_ONCE {
        return Some(format!("Give 1 to {AT_ONCE} records."));
    }

    let mut seen = HashSet::new();

    for record in wanted {
        let unknown = record["values"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|value| value["field"].as_str())
            .find(|name| list.named(name).is_none());

        if let Some(name) = unknown {
            return Some(Refused::no_field(name).to_string());
        }

        let (id, version) = (record["id"].as_u64(), record["version"].as_u64());

        let refused = match (id, version) {
            (None, None) => continue,
            (Some(id), Some(version)) => match known.get(&id) {
                None => Refused::Gone(id),
                Some(record) if u64::from(record.version) != version => Refused::Stale(id),
                Some(_) if !seen.insert(id) => Refused::Other(format!("Record {id} is in there twice.")),
                Some(_) => continue,
            },
            _ => Refused::half_known(),
        };

        return Some(refused.to_string());
    }

    None
}

/// What a yes for the rest of the request covers, once `approvals::covers_request` says that it can.
pub async fn yes_to(run: &Run, asked: &[&ListChange], tools: &[&str]) -> laravel::Result<Vec<YesToList>> {
    let joined = taken_in(run).await?;

    Ok(asked
        .iter()
        .zip(tools)
        .map(|(change, tool)| YesToList {
            tool: (*tool).to_owned(),
            list: change.list,
            outside: change.outside,
            joined,
        })
        .collect())
}

/// What its owner said yes to for the rest of this run. A message it took in since asks for something new.
pub async fn covered(run: &Run) -> laravel::Result<Vec<YesToList>> {
    let Some(yes) = &run.yes_to_lists else {
        return Ok(Vec::new());
    };
    let joined = taken_in(run).await?;

    Ok(yes.iter().filter(|yes| yes.joined == joined).cloned().collect())
}

async fn taken_in(run: &Run) -> laravel::Result<u64> {
    Run::query().filter(Run::joined.eq(run.id)).count().await
}

async fn by_id(list: &List, wanted: &[Value]) -> laravel::Result<HashMap<u64, Record>> {
    let ids: Vec<u64> = wanted.iter().filter_map(|record| record["id"].as_u64()).collect();

    if ids.is_empty() {
        return Ok(HashMap::new());
    }

    let records = Record::query()
        .filter(Record::list_id.eq(list.id))
        .filter(Record::deleted_at.is_null())
        .filter(Record::id.is_in(ids))
        .get()
        .await?;

    Ok(records.into_iter().map(|record| (record.id, record)).collect())
}

fn count(records: u64) -> String {
    if records == 1 {
        "1 record".to_owned()
    } else {
        format!("{records} records")
    }
}

async fn saved(
    list: &List,
    wanted: &[Value],
    known: &HashMap<u64, Record>,
    person: Person,
) -> laravel::Result<Vec<String>> {
    let nothing = Vec::new();
    let values = |record: &Value| record["values"].as_array().cloned().unwrap_or_else(|| nothing.clone());
    let named = |value: &Value| value["field"].as_str().and_then(|name| list.named(name)).cloned();
    let fields: Vec<Field> = wanted
        .iter()
        .flat_map(values)
        .filter_map(|value| named(&value))
        .collect();
    let titles = lists::linked_titles(list.space_id, fields.iter()).await?;
    let mut lines = Vec::new();

    for record in wanted {
        let old = record["id"].as_u64().and_then(|id| known.get(&id));

        lines.push(if record["id"].is_null() {
            "New record".to_owned()
        } else {
            called(list, record, known, person)
        });

        for value in values(record) {
            let field = named(&value);
            let name = one_line(value["field"].as_str().unwrap_or_default());

            if let (Some(old), Some(field)) = (old, &field) {
                let now = lists::shown(old, field, &titles);
                lines.push(format!("  - {name}: {}", indented(&shortened(&now))));
            }

            let new = value["value"].as_str().unwrap_or_default();
            lines.push(format!(
                "  + {name}: {}",
                indented(&with_title(new, field.as_ref(), &titles))
            ));
        }
    }

    Ok(lines)
}

/// What a record is called, on one line, so it can't pass for another line of this.
fn called(list: &List, wanted: &Value, known: &HashMap<u64, Record>, person: Person) -> String {
    let id = &wanted["id"];

    let Some(record) = id.as_u64().and_then(|id| known.get(&id)) else {
        return format!("Record {id}, which isn’t in this list");
    };

    let title = one_line(&record.title(list));
    let from = if record.is_from_others(person.id()) {
        BY_OTHERS
    } else {
        ""
    };

    format!("“{}”{from}", shortened(&title))
}

/// A link is sent as an id, which says nothing by itself.
fn with_title(value: &str, field: Option<&Field>, titles: &Titles) -> String {
    let title = field
        .and_then(|field| titles.get(&field.list?))
        .and_then(|titles| titles.get(&value.trim().parse().ok()?));

    title.map_or_else(|| value.to_owned(), |title| format!("{title} ({})", value.trim()))
}

fn shortened(text: &str) -> String {
    let length = text.chars().count();

    if length <= MAX_NOW {
        return text.to_owned();
    }

    let start: String = text.chars().take(MAX_NOW).collect();

    format!("{start}… ({length} characters in all)")
}

/// So it can't pass for another line of this.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn indented(text: &str) -> String {
    let breaks = ['\n', '\r', '\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}'];

    text.replace("\r\n", "\n").replace(breaks, "\n      ")
}

/// What fits into a message of a delete, and how many more there are.
pub fn first_few(change: &ListChange) -> (String, Option<String>) {
    let lines: Vec<_> = change.what.lines().collect();
    let (first, rest) = lines.split_at(lines.len().min(NAMED));
    let others = if rest.iter().any(|line| line.ends_with(BY_OTHERS)) {
        ", some written by someone else, or from outside"
    } else {
        ""
    };

    (
        first.join("\n"),
        (!rest.is_empty()).then(|| format!("And {} more{others}.", rest.len())),
    )
}

/// The same for the checking model. The call it goes with has everything that would be written, but not whose
/// words the records are or what they say now. The first few come whole, and the others by name.
pub fn for_model(change: &ListChange) -> Value {
    let mut records = 0;
    let mut what = Vec::new();
    let mut others = Vec::new();

    for line in change.what.lines() {
        let is_record = !line.starts_with("  ");
        records += usize::from(is_record);

        let line = if is_record { briefly(line) } else { line.to_owned() };

        if records <= SEEN_BY_MODEL {
            what.push(line);
        } else if is_record {
            others.push(line);
        }
    }

    json!({ "title": change.title, "what": what.join("\n"), "other_records": others.join("\n") })
}

/// A record's line, with a short title and mark.
fn briefly(line: &str) -> String {
    let (title, mark) = match line.strip_suffix(BY_OTHERS) {
        Some(title) => (title, " (by others)"),
        None => (line, ""),
    };

    if title.chars().count() <= MAX_TITLE {
        return format!("{title}{mark}");
    }

    let start: String = title.chars().take(MAX_TITLE).collect();

    format!("{start}…”{mark}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(what: String) -> ListChange {
        ListChange {
            title: "Change".to_owned(),
            what,
            covers: None,
            list: 1,
            fields: Fields::new(),
            outside: false,
        }
    }

    #[test]
    fn the_checking_model_gets_a_few_whole_records_and_every_title() {
        let records = |records| vec!["“A”\n  - Note: a\n      b\n  + Note: c"; records].join("\n");

        assert_eq!(for_model(&change(records(10)))["what"], records(10));
        assert_eq!(for_model(&change(records(10)))["other_records"], "");
        assert_eq!(for_model(&change(records(13)))["what"], records(10));
        assert_eq!(for_model(&change(records(13)))["other_records"], "“A”\n“A”\n“A”");

        let long = format!("- “{}”{BY_OTHERS}", "ü".repeat(200));
        let shown = for_model(&change(vec![long; 50].join("\n"))).to_string();
        assert_eq!(shown.matches("…” (by others)").count(), 50);
        assert!(shown.chars().count() < 5000, "{shown}");
    }

    #[test]
    fn nothing_in_a_value_starts_a_line() {
        for text in ["a\nb", "a\r\nb", "a\rb", "a\u{2028}b", "a\u{b}b"] {
            assert_eq!(indented(text), "a\n      b");
            assert_eq!(one_line(text), "a b");
        }
    }
}
