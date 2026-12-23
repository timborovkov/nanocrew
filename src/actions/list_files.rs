//! Lists as CSV files, to take somewhere else or to bring in.

use std::collections::{BTreeMap, HashMap};

use super::lists::{self, Author, Entry, Refused, Source, Titles, Values};
use crate::models::list::MAX_NAME;
use crate::models::{Field, FieldKind, List, Person};
use crate::services::csv::{self, Cell};

/// Someone with more than this is better off in batches, and can undo a wrong one more easily.
const MAX_ROWS: usize = 1_000;

/// Everything in a list, oldest first, in the order of its fields.
pub async fn export(list: &List) -> laravel::Result<String> {
    let fields = &list.fields.0;
    let titles = lists::linked_titles(list.space_id, fields.iter()).await?;
    let mut rows = vec![fields.iter().map(|field| Cell::Text(field.name.clone())).collect()];

    for record in lists::records(list).await?.iter().rev() {
        let cells = fields.iter().map(|field| {
            let text = lists::shown(record, field, &titles);

            match field.kind {
                FieldKind::Text | FieldKind::Choice | FieldKind::Link => Cell::Text(text),
                FieldKind::Number | FieldKind::Money | FieldKind::Date | FieldKind::YesNo => Cell::Plain(text),
            }
        });

        rows.push(cells.collect());
    }

    Ok(csv::write(&rows))
}

/// What the file is called, with nothing in it that a folder or a header can't have.
pub fn name(list: &List) -> String {
    let name: String = list
        .name
        .chars()
        .map(|letter| if letter.is_alphanumeric() { letter } else { '-' })
        .collect();
    let name = name.trim_matches('-');

    format!("{}.csv", if name.is_empty() { "list" } else { name })
}

/// Add the rows of a file as records. Its first row has the names of fields. Whoever picked the file may
/// not have written it, so what's in it always counts as from outside. Gives back what was left out of it.
pub async fn import(
    list: &List,
    person: impl Into<Person>,
    bytes: &[u8],
) -> laravel::Result<Result<Vec<String>, String>> {
    let titles = lists::linked_titles(list.space_id, list.fields.0.iter()).await?;
    let (entries, left_out) = match read(list, &titles, bytes) {
        Ok(read) => read,
        Err(reason) => return Ok(Err(reason)),
    };
    let author = Author {
        person: person.into(),
        outside: true,
    };

    Ok(
        match lists::save_from(Source::File(&lists::new_key()), list, author, entries).await? {
            Ok(_) => Ok(left_out),
            // The first row has the names, so what people see as row 2 is the first record...
            Err(Refused::Value {
                entry, name, reason, ..
            }) => Err(format!("Row {}, {name}: {reason}", entry + 2)),
            Err(refused) => Err(refused.to_string()),
        },
    )
}

/// How many different choices that aren't there someone hears about by name.
const MAX_LEFT_OUT: usize = 10;

fn read(list: &List, titles: &Titles, bytes: &[u8]) -> Result<(Vec<Entry>, Vec<String>), String> {
    let file = std::str::from_utf8(bytes).map_err(|_| "This isn't a CSV file in UTF-8. Save it as that first.")?;
    let mut rows = csv::read(file)?.into_iter();
    let names = rows.next().ok_or("This file is empty.")?;
    let mut fields = Vec::with_capacity(names.len());

    for name in &names {
        let name = csv::unguarded(name.trim());
        let field = list
            .fields
            .0
            .iter()
            .find(|field| field.name.to_lowercase() == name.to_lowercase())
            .ok_or_else(|| {
                let known: Vec<_> = list.fields.0.iter().map(|field| field.name.as_str()).collect();

                format!("The column “{name}” isn't in this list. It has: {}.", known.join(", "))
            })?;

        if fields.contains(&field) {
            return Err(format!("The column “{name}” is there twice."));
        }

        fields.push(field);
    }

    if rows.len() == 0 {
        return Err("This file has no rows below the first one.".to_owned());
    }

    if rows.len() > MAX_ROWS {
        return Err(format!(
            "This file has {} rows, and {MAX_ROWS} is the most at once.",
            rows.len()
        ));
    }

    let links = links(&fields, titles);
    // By field and choice, how many rows had it...
    let mut unknown: BTreeMap<(usize, String), usize> = BTreeMap::new();

    let entries = rows
        .enumerate()
        .map(|(index, row)| {
            if row.len() > fields.len() {
                return Err(format!("Row {} has more cells than there are columns.", index + 2));
            }

            let mut values = Values::new();

            for (column, (field, cell)) in fields.iter().zip(row).enumerate() {
                let mut text = csv::unguarded(&cell).trim().to_owned();

                // It may have been taken away since the file was made, and that's no reason to refuse the rest...
                if field.kind == FieldKind::Choice && !text.is_empty() && !field.choices.contains(&text) {
                    *unknown.entry((column, std::mem::take(&mut text))).or_default() += 1;
                }

                let is_named = field.kind == FieldKind::Link && !text.is_empty();

                let text = if is_named {
                    let found = links.get(&(field.id.as_str(), text.to_lowercase()));

                    match found.map(Vec::as_slice) {
                        Some([id]) => id.to_string(),
                        Some(_) => {
                            return Err(format!(
                                "Row {}, {}: more than one is called “{text}”.",
                                index + 2,
                                field.name
                            ));
                        }
                        None => {
                            return Err(format!(
                                "Row {}, {}: nothing is called “{text}”.",
                                index + 2,
                                field.name
                            ));
                        }
                    }
                } else {
                    text
                };

                values.insert(field.id.clone(), text);
            }

            Ok(Entry { seen: None, values })
        })
        .collect::<Result<_, String>>()?;

    let more = unknown.len().saturating_sub(MAX_LEFT_OUT);
    let mut left_out: Vec<String> = unknown
        .into_iter()
        .take(MAX_LEFT_OUT)
        .map(|((column, choice), rows)| {
            let choice: String = choice.chars().take(MAX_NAME).collect();
            let rows = if rows == 1 {
                "1 row".to_owned()
            } else {
                format!("{rows} rows")
            };

            format!(
                "“{choice}” isn't a choice of “{}” any more, so {rows} came in without it.",
                fields[column].name
            )
        })
        .collect();

    if more > 0 {
        left_out.push(format!("The same goes for {more} more choices."));
    }

    Ok((entries, left_out))
}

/// The records with a name, for each field that links to them.
fn links<'a>(fields: &[&'a Field], titles: &Titles) -> HashMap<(&'a str, String), Vec<u64>> {
    let mut links: HashMap<_, Vec<u64>> = HashMap::new();

    for field in fields {
        let Some(titles) = field.list.and_then(|list| titles.get(&list)) else {
            continue;
        };

        for (id, title) in titles {
            links
                .entry((field.id.as_str(), title.to_lowercase()))
                .or_default()
                .push(*id);
        }
    }

    links
}
