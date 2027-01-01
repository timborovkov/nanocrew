//! The lists of a space and what's in them. Every read and change of a record goes through here, whether
//! a person makes it on a page or a nano with its tools.

use std::collections::{BTreeMap, HashMap, HashSet};

use laravel::db::{self, Json};
use laravel::model::{create, update};
use laravel::time::{SignedDuration, Timestamp};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::actions::list_changes::{Fields, has_still};
use crate::models::list::{MAX_CHOICES, MAX_FIELDS, MAX_NAME};
use crate::models::{Field, FieldKind, List, Person, Record};
use crate::services::feed::Feed;

const MAX_LISTS: u64 = 50;
const MAX_RECORDS: u64 = 5_000;
const MAX_RECORD_BYTES: usize = 16 * 1024;
const MAX_LIST_BYTES: u64 = 8 * 1024 * 1024;

/// How long a deleted record can be brought back.
const KEPT_DELETED: SignedDuration = SignedDuration::from_hours(30 * 24);

/// How much of a list can be deleted at a time, apart from what's in it. Twice as much as it holds, so
/// it can be emptied and filled again.
const MAX_DELETED: u64 = 2 * MAX_RECORDS;
const MAX_DELETED_BYTES: u64 = 2 * MAX_LIST_BYTES;

/// How many of the last deletions and files a list's page shows, and how many records of each.
const SHOWN_DELETIONS: usize = 500;
const SHOWN_IN_DELETION: usize = 100;
const SHOWN_IMPORTS: u32 = 20;

/// Whose words something holds.
#[derive(Clone, Copy, Debug)]
pub struct Author {
    /// Who typed it, or for whom a nano wrote it.
    pub person: Person,
    /// A stranger may have had a hand in it.
    pub outside: bool,
}

impl<T: Into<Person>> From<T> for Author {
    fn from(person: T) -> Self {
        Self {
            person: person.into(),
            outside: false,
        }
    }
}

/// A field on its way to a list.
#[derive(Clone, Debug)]
pub struct NewField {
    pub name: String,
    pub kind: FieldKind,
    pub choices: Vec<String>,
    pub currency: Option<String>,
    pub list: Option<u64>,
}

#[derive(Debug, Default)]
pub struct Change {
    pub name: Option<String>,
    pub add: Vec<NewField>,
    /// A field's id or name, and what it's called from now on.
    pub rename: Vec<(String, String)>,
    pub remove: Vec<String>,
    /// A field, and everything it can be from now on.
    pub choices: Vec<(String, Vec<String>)>,
    /// The fields someone said yes to this with. It's only done while they're still called that.
    pub shown: Fields,
}

/// What someone wants a record to say, by the ids of fields. Fields that aren't there stay as they are.
pub type Values = BTreeMap<String, String>;

/// A record and the version of it that someone saw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seen {
    pub id: u64,
    pub version: u32,
}

/// A record to add, or to change if it was `seen`.
#[derive(Clone, Debug)]
pub struct Entry {
    pub seen: Option<Seen>,
    pub values: Values,
}

/// Why nothing was saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The value of one field, in the entry with this number, counted from zero.
    Value {
        entry: usize,
        field: String,
        name: String,
        reason: String,
    },
    /// Someone changed this record first.
    Stale(u64),
    /// It was deleted, or it was never there.
    Gone(u64),
    /// Another list has this name. It's how that one spells it.
    Taken(String),
    /// A form was sent again, and what it added the first time isn't the same any more.
    Added,
    Other(String),
}

impl Refused {
    pub fn no_field(name: &str) -> Self {
        Self::Other(format!("This list has no field “{name}”."))
    }

    /// Only an id, or only a version.
    pub fn half_known() -> Self {
        Self::Other("To change a record, give its `id` and the `version` you saw.".to_owned())
    }
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Value {
                entry, name, reason, ..
            } => write!(f, "Record {}, {name}: {reason}", entry + 1),
            Self::Stale(id) => write!(f, "Record {id} has changed since. Look at it again, then change it."),
            Self::Gone(id) => write!(f, "There's no record {id} in this list."),
            Self::Taken(name) => write!(f, "There's a list called “{name}” already."),
            Self::Added => {
                f.write_str("This was added already, but it says something else by now or was deleted. To add this as well, press Add again.")
            }
            Self::Other(reason) => f.write_str(reason),
        }
    }
}

/// For whoever only needs to hear why, such as a nano.
impl From<Refused> for laravel::Error {
    fn from(refused: Refused) -> Self {
        laravel::abort_with(422, refused.to_string())
    }
}

/// A space's lists, by name.
pub async fn of(space_id: u64) -> laravel::Result<Vec<List>> {
    let mut lists = List::query().filter(List::space_id.eq(space_id)).get().await?;
    lists.sort_by_key(|list| (list.name.to_lowercase(), list.id));

    Ok(lists)
}

/// A list, as long as it's in this space. Any other looks like it isn't there.
pub async fn find(space_id: u64, id: u64) -> laravel::Result<Option<List>> {
    List::query()
        .filter(List::id.eq(id))
        .filter(List::space_id.eq(space_id))
        .first()
        .await
}

/// A list, as a panel shows it.
#[derive(Serialize)]
pub struct Listed {
    id: u64,
    name: String,
    records: u64,
}

pub async fn listed(space_id: u64) -> laravel::Result<Vec<Listed>> {
    let counts = counts(space_id).await?;

    Ok(of(space_id)
        .await?
        .into_iter()
        .map(|list| Listed {
            records: counts.get(&list.id).copied().unwrap_or_default(),
            id: list.id,
            name: list.name,
        })
        .collect())
}

/// How many records each list in a space has.
pub async fn counts(space_id: u64) -> laravel::Result<HashMap<u64, u64>> {
    #[derive(db::FromRow)]
    struct Count {
        list_id: u64,
        records: u64,
    }

    let counts: Vec<Count> = db::query!(
        "SELECT records.list_id, COUNT(*) AS records FROM records JOIN lists ON lists.id = records.list_id
        WHERE lists.space_id = {space_id} AND records.deleted_at IS NULL GROUP BY records.list_id"
    )
    .select_as()
    .await?;

    Ok(counts.into_iter().map(|count| (count.list_id, count.records)).collect())
}

pub async fn count(list: &List) -> laravel::Result<u64> {
    Record::query()
        .filter(Record::list_id.eq(list.id))
        .filter(Record::deleted_at.is_null())
        .count()
        .await
}

/// What's in a list, the newest first.
pub async fn records(list: &List) -> laravel::Result<Vec<Record>> {
    Record::query()
        .filter(Record::list_id.eq(list.id))
        .filter(Record::deleted_at.is_null())
        .order_by(Record::id.desc())
        .get()
        .await
}

/// The records added last.
pub async fn newest(list: &List, most: u64) -> laravel::Result<Vec<Record>> {
    Record::query()
        .filter(Record::list_id.eq(list.id))
        .filter(Record::deleted_at.is_null())
        .order_by(Record::id.desc())
        .limit(most)
        .get()
        .await
}

/// What was deleted lately, the last one first.
pub async fn deleted(list: &List) -> laravel::Result<Vec<Record>> {
    Record::query()
        .filter(Record::list_id.eq(list.id))
        .filter(Record::deleted_at.gt(kept_since()))
        .order_by(Record::deleted_at.desc())
        .order_by(Record::id.desc())
        .get()
        .await
}

/// What the records are called that a list's links lead to, by list and record.
pub type Titles = HashMap<u64, HashMap<u64, String>>;

pub async fn linked_titles<'a>(space_id: u64, fields: impl Iterator<Item = &'a Field>) -> laravel::Result<Titles> {
    let mut titles = Titles::new();

    for id in fields.filter_map(|field| field.list) {
        if titles.contains_key(&id) {
            continue;
        }

        let Some(list) = find(space_id, id).await? else {
            continue;
        };

        titles.insert(id, titles_in(&list).await?);
    }

    Ok(titles)
}

/// What everything in a list is called. It reads nothing else of it, because a list can hold megabytes.
pub async fn titles_in(list: &List) -> laravel::Result<HashMap<u64, String>> {
    let Some(field) = list.title() else {
        return Ok(HashMap::new());
    };
    let (list_id, path) = (list.id, format!("$.{}", field.id));
    let titles: Vec<(u64, Option<Json<Value>>)> =
        db::query!("SELECT id, \"values\" -> {path} FROM records WHERE list_id = {list_id} AND deleted_at IS NULL")
            .select_as()
            .await?;

    Ok(titles
        .into_iter()
        .map(|(id, title)| (id, title.map_or_else(String::new, |Json(title)| field.write(&title))))
        .collect())
}

pub fn titles(list: &List, records: &[Record]) -> HashMap<u64, String> {
    records.iter().map(|record| (record.id, record.title(list))).collect()
}

/// A value the way people read it, with a link by its record's name.
pub fn shown(record: &Record, field: &Field, titles: &Titles) -> String {
    match (field.kind, record.values.0.get(&field.id).and_then(Value::as_u64)) {
        (FieldKind::Link, Some(id)) => field
            .list
            .and_then(|list| titles.get(&list)?.get(&id).cloned())
            .unwrap_or_default(),
        (FieldKind::Link, None) => String::new(),
        _ => record.text(field),
    }
}

pub async fn make(
    space_id: u64,
    author: impl Into<Author>,
    name: &str,
    fields: Vec<NewField>,
) -> laravel::Result<Result<List, Refused>> {
    let author = author.into();
    let name = match called(name) {
        Ok(name) => name,
        Err(refused) => return Ok(Err(refused)),
    };

    let made = db::transaction(async |_tx| {
        let lists = of(space_id).await?;

        if lists.len() as u64 >= MAX_LISTS {
            return refuse(format!("This space has {MAX_LISTS} lists, which is the most."));
        }

        if let Some(taken) = lists
            .iter()
            .find(|list| list.name.to_lowercase() == name.to_lowercase())
        {
            return Ok(Err(Refused::Taken(taken.name.clone())));
        }

        let mut kept = Vec::new();
        let made_fields = match add_fields(&mut kept, 0, fields, &lists) {
            Ok(made) => made,
            Err(refused) => return Ok(Err(refused)),
        };

        if kept.first().is_none_or(|field| field.kind != FieldKind::Text) {
            return refuse("The first field says what a record is called, so it has to be text.");
        }

        let list = create!(List {
            space_id: space_id,
            maker_id: author.person.id(),
            writer_id: author.person.id(),
            name: name.as_str(),
            fields: Json(kept),
            made_fields: made_fields,
            outside: author.outside,
        })
        .await?;

        Ok(Ok(list))
    })
    .await?;

    if let Ok(list) = &made {
        announce(list).await?;
    }

    Ok(made)
}

pub async fn change(list: &List, author: impl Into<Author>, change: Change) -> laravel::Result<Result<List, Refused>> {
    let author = author.into();

    let changed = db::transaction(async |_tx| {
        let lists = of(list.space_id).await?;
        let Some(mut list) = lists.iter().find(|other| other.id == list.id).cloned() else {
            return refuse("There's no list with that id.");
        };

        if let Err(refused) = has_still(&list, &change.shown) {
            return Ok(Err(refused));
        }

        let (name, fields, made) = match redone(&list, change, &lists).await? {
            Ok(redone) => redone,
            Err(refused) => return Ok(Err(refused)),
        };
        let outside = author.outside || list.is_from_others(author.person.id());

        update!(list {
            name: name,
            fields: Json(fields),
            made_fields: made,
            writer_id: author.person.id(),
            outside: outside,
        })
        .await?;

        Ok(Ok(list))
    })
    .await?;

    if changed.is_ok() {
        announce(list).await?;
    }

    Ok(changed)
}

/// A list's name, its fields and how many it ever had, once everything in a change is done.
async fn redone(
    list: &List,
    change: Change,
    lists: &[List],
) -> laravel::Result<Result<(String, Vec<Field>, u32), Refused>> {
    let name = match change.name.as_deref().map(called).transpose() {
        Ok(name) => name.unwrap_or_else(|| list.name.clone()),
        Err(refused) => return Ok(Err(refused)),
    };
    let is_taken = |other: &&List| other.id != list.id && other.name.to_lowercase() == name.to_lowercase();

    if let Some(taken) = lists.iter().find(is_taken) {
        return Ok(Err(Refused::Taken(taken.name.clone())));
    }

    let mut fields = list.fields.0.clone();
    let at = |name: &str| {
        let id = list.named(name).map(|field| field.id.clone());

        id.ok_or_else(|| Refused::no_field(name))
    };

    for field in change.remove {
        let id = match at(&field) {
            Ok(id) => id,
            Err(refused) => return Ok(Err(refused)),
        };

        if list.title().is_some_and(|title| title.id == id) {
            return refuse("The first field says what a record is called, so it has to stay.");
        }

        // Nobody could bring those back. A deleted record would come back without it...
        let filled = |records: Vec<Record>| {
            records
                .iter()
                .filter(|record| record.values.0.contains_key(&id))
                .count()
        };
        let here = filled(records(list).await?);
        let gone = filled(deleted(list).await?);

        if here > 0 {
            return refuse(format!(
                "{here} records have something in “{field}”. Empty it in those first, if your owner wants it gone."
            ));
        }

        if gone > 0 {
            return refuse(format!(
                "{gone} deleted records have something in “{field}”, and people can still bring those back. It can \
                 go 30 days after the last of them was deleted."
            ));
        }

        fields.retain(|field| field.id != id);
    }

    for (field, name) in change.rename {
        let found = at(&field).and_then(|id| Ok((id, called(&name)?)));

        match found {
            Ok((id, name)) => fields
                .iter_mut()
                .filter(|field| field.id == id)
                .for_each(|field| field.name.clone_from(&name)),
            Err(refused) => return Ok(Err(refused)),
        }
    }

    for (field, choices) in change.choices {
        let found = at(&field).and_then(|id| Ok((id, check_choices(&field, choices)?)));

        match found {
            Ok((id, choices)) => {
                let field = fields
                    .iter_mut()
                    .find(|other| other.id == id && other.kind == FieldKind::Choice);

                match field {
                    Some(field) => field.choices = choices,
                    None => return refuse("Only a choice has choices."),
                }
            }
            Err(refused) => return Ok(Err(refused)),
        }
    }

    Ok(add_fields(&mut fields, list.made_fields, change.add, lists).map(|made| (name, fields, made)))
}

/// Add fields to the ones a list has, and check all of them together. Gives back how many it ever had.
fn add_fields(fields: &mut Vec<Field>, mut made: u32, new: Vec<NewField>, lists: &[List]) -> Result<u32, Refused> {
    let other = |reason: String| Err(Refused::Other(reason));

    for field in new {
        let name = called(&field.name)?;
        made += 1;

        let mut kept = Field {
            id: format!("f{made}"),
            name,
            kind: field.kind,
            choices: Vec::new(),
            currency: None,
            list: None,
        };

        match field.kind {
            FieldKind::Choice => kept.choices = check_choices(&kept.name, field.choices)?,
            FieldKind::Money => {
                let currency = field.currency.unwrap_or_default().trim().to_uppercase();

                if currency.len() != 3 || !currency.chars().all(|letter| letter.is_ascii_uppercase()) {
                    return other(format!(
                        "Give “{}” a `currency` of three letters, such as EUR.",
                        kept.name
                    ));
                }

                kept.currency = Some(currency);
            }
            FieldKind::Link => {
                let id = field.list.filter(|id| lists.iter().any(|list| list.id == *id));

                kept.list = Some(id.ok_or_else(|| {
                    Refused::Other(format!(
                        "Give “{}” the id of the `list` it leads to, from list_lists.",
                        kept.name
                    ))
                })?);
            }
            FieldKind::Text | FieldKind::Number | FieldKind::Date | FieldKind::YesNo => {}
        }

        fields.push(kept);
    }

    if fields.is_empty() || fields.len() > MAX_FIELDS {
        return other(format!("A list has 1 to {MAX_FIELDS} fields."));
    }

    let mut names = HashSet::new();

    for field in fields {
        let name = field.name.to_lowercase();

        // It would read like an id...
        let is_id = name.strip_prefix('f').is_some_and(|rest| rest.parse::<u32>().is_ok());

        if is_id || !names.insert(name) {
            return other(format!("Two fields can't both be called “{}”.", field.name));
        }
    }

    Ok(made)
}

fn check_choices(field: &str, choices: Vec<String>) -> Result<Vec<String>, Refused> {
    let mut kept = Vec::with_capacity(choices.len());

    for choice in choices {
        let choice = called(&choice)?;

        if !kept.contains(&choice) {
            kept.push(choice);
        }
    }

    if kept.is_empty() || kept.len() > MAX_CHOICES {
        return Err(Refused::Other(format!("Give “{field}” 1 to {MAX_CHOICES} `choices`.")));
    }

    Ok(kept)
}

/// The name of a list, a field or a choice, on one line.
fn called(name: &str) -> Result<String, Refused> {
    let name = super::pages::in_one_line(name);

    if name.is_empty() || name.chars().count() > MAX_NAME {
        return Err(Refused::Other(format!("A name has 1 to {MAX_NAME} characters.")));
    }

    Ok(name)
}

/// Delete a list with everything in it, for good.
pub async fn delete(list: List) -> laravel::Result<()> {
    let gone = list.clone();
    list.delete().await?;

    announce(&gone).await
}

/// How new records get to a list.
#[derive(Clone, Copy, Debug)]
pub enum Source<'a> {
    /// One at a time or a few, with nothing to remember about it.
    Direct,
    /// A form that sends this key each time it tries, because an answer can get lost.
    Form(&'a str),
    /// A file, with a key for everything in it.
    File(&'a str),
}

/// Add and change records. All of it is saved, or nothing.
pub async fn save(
    list: &List,
    author: impl Into<Author>,
    entries: Vec<Entry>,
) -> laravel::Result<Result<Vec<Record>, Refused>> {
    save_from(Source::Direct, list, author, entries).await
}

pub async fn save_from(
    source: Source<'_>,
    list: &List,
    author: impl Into<Author>,
    entries: Vec<Entry>,
) -> laravel::Result<Result<Vec<Record>, Refused>> {
    let author = author.into();
    let (form_key, imported_in) = match source {
        Source::Direct => (None, None),
        Source::Form(key) => (Some(key), None),
        Source::File(key) => (None, Some(key)),
    };

    let saved = db::transaction(async |_tx| {
        // Its fields may have changed since...
        let Some(list) = List::find(list.id).await? else {
            return refuse("This list was deleted.");
        };

        if let Some(first) = added_before(&list, form_key).await? {
            return repeated(&list, first, entries).await;
        }

        let mut ready = Vec::with_capacity(entries.len());
        let mut met = HashSet::new();

        // Everything is checked before anything is written...
        for (index, entry) in entries.into_iter().enumerate() {
            let old = match entry.seen {
                Some(seen) => match look_up(&list, seen).await? {
                    Ok(record) if met.insert(record.id) => Some(record),
                    Ok(record) => return refuse(format!("Change record {} only once.", record.id)),
                    Err(refused) => return Ok(Err(refused)),
                },
                None => None,
            };

            match filled_in(&list, index, old.as_ref(), entry.values).await? {
                Ok(values) => ready.push((old, values)),
                Err(refused) => return Ok(Err(refused)),
            }
        }

        if let Some(refused) = over_the_limit(&list, &ready).await? {
            return Ok(Err(refused));
        }

        let mut saved = Vec::with_capacity(ready.len());

        for (old, values) in ready {
            saved.push(match old {
                Some(mut record) => {
                    let outside = author.outside || record.is_from_others(author.person.id());

                    update!(record {
                        values: Json(values),
                        version: record.version + 1,
                        writer_id: author.person.id(),
                        outside: outside,
                    })
                    .await?;

                    record
                }
                None => {
                    create!(Record {
                        list_id: list.id,
                        writer_id: author.person.id(),
                        values: Json(values),
                        version: 1_u32,
                        outside: author.outside,
                        form_key: form_key,
                        imported_in: imported_in,
                    })
                    .await?
                }
            });
        }

        Ok(Ok(saved))
    })
    .await?;

    if saved.is_ok() {
        announce(list).await?;
    }

    Ok(saved)
}

/// What a form added when it sent the same thing before.
async fn added_before(list: &List, form_key: Option<&str>) -> laravel::Result<Option<Record>> {
    let Some(key) = form_key else { return Ok(None) };

    Record::query()
        .filter(Record::list_id.eq(list.id))
        .filter(Record::form_key.eq(key))
        .first()
        .await
}

/// The first one is the answer to a repeat. If that says something else now, or they typed something else
/// since, they hear that it was added, because what they have on screen isn't saved.
async fn repeated(list: &List, first: Record, entries: Vec<Entry>) -> laravel::Result<Result<Vec<Record>, Refused>> {
    if first.deleted_at.is_some() {
        return Ok(Err(Refused::Added));
    }

    for entry in entries {
        match filled_in(list, 0, None, entry.values).await? {
            Ok(values) if values == first.values.0 => {}
            _ => return Ok(Err(Refused::Added)),
        }
    }

    Ok(Ok(vec![first]))
}

/// The record someone saw, if it's still like that.
async fn look_up(list: &List, seen: Seen) -> laravel::Result<Result<Record, Refused>> {
    let record = Record::query()
        .filter(Record::id.eq(seen.id))
        .filter(Record::list_id.eq(list.id))
        .filter(Record::deleted_at.is_null())
        .first()
        .await?;

    Ok(match record {
        Some(record) if record.version == seen.version => Ok(record),
        Some(record) => Err(Refused::Stale(record.id)),
        None => Err(Refused::Gone(seen.id)),
    })
}

/// What a record says with these values in it.
async fn filled_in(
    list: &List,
    entry: usize,
    old: Option<&Record>,
    values: Values,
) -> laravel::Result<Result<Map<String, Value>, Refused>> {
    let mut all = old.map(|record| record.values.0.clone()).unwrap_or_default();
    all.retain(|id, _| list.field(id).is_some());

    let wrong = |field: &Field, reason: String| {
        Ok(Err(Refused::Value {
            entry,
            field: field.id.clone(),
            name: field.name.clone(),
            reason,
        }))
    };

    for (id, typed) in values {
        let Some(field) = list.field(&id) else {
            return refuse(format!("This list has no field “{id}”."));
        };

        let value = match field.read(&typed) {
            Ok(value) => value,
            Err(reason) => return wrong(field, reason),
        };

        match value {
            // One that was there already may lead to a record that's deleted now...
            Some(value) if all.get(&field.id) != Some(&value) => {
                if field.kind == FieldKind::Link && !is_linkable(list, field, &value).await? {
                    return wrong(field, "Pick one from the list.".to_owned());
                }

                all.insert(field.id.clone(), value);
            }
            Some(_) => {}
            None => {
                all.remove(&field.id);
            }
        }
    }

    if let Some(title) = list.title().filter(|title| !all.contains_key(&title.id)) {
        return wrong(title, "Fill this in.".to_owned());
    }

    if serde_json::to_vec(&all)?.len() > MAX_RECORD_BYTES {
        return refuse("That's too much for one record.");
    }

    Ok(Ok(all))
}

async fn is_linkable(list: &List, field: &Field, value: &Value) -> laravel::Result<bool> {
    let (Some(target), Some(record)) = (field.list, value.as_u64()) else {
        return Ok(false);
    };

    if find(list.space_id, target).await?.is_none() {
        return Ok(false);
    }

    Record::query()
        .filter(Record::id.eq(record))
        .filter(Record::list_id.eq(target))
        .filter(Record::deleted_at.is_null())
        .exists()
        .await
}

async fn over_the_limit(
    list: &List,
    ready: &[(Option<Record>, Map<String, Value>)],
) -> laravel::Result<Option<Refused>> {
    let mut added = Size::default();
    let mut replaced = 0;

    for (old, values) in ready {
        added.bytes += bytes_of(values)?;

        match old {
            Some(record) => replaced += bytes_of(&record.values.0)?,
            None => added.records += 1,
        }
    }

    // Someone who makes a full list smaller is on the way to repairing it...
    if added.records == 0 && added.bytes <= replaced {
        return Ok(None);
    }

    let now = size(list, false).await?;

    Ok(no_room(Size {
        records: now.records + added.records,
        bytes: (now.bytes + added.bytes).saturating_sub(replaced),
    }))
}

fn bytes_of(values: &Map<String, Value>) -> laravel::Result<u64> {
    Ok(serde_json::to_vec(values)?.len() as u64)
}

fn no_room(size: Size) -> Option<Refused> {
    if size.records > MAX_RECORDS {
        Some(Refused::Other(format!("A list has room for {MAX_RECORDS} records.")))
    } else if size.bytes > MAX_LIST_BYTES {
        Some(Refused::Other("This list is full.".to_owned()))
    } else {
        None
    }
}

/// How many records there are, and how much they take up.
#[derive(Clone, Copy, Debug, Default, db::FromRow)]
struct Size {
    records: u64,
    bytes: u64,
}

/// The size of what's in a list, or of what was deleted from it.
async fn size(list: &List, deleted: bool) -> laravel::Result<Size> {
    let list_id = list.id;
    let size: Vec<Size> = db::query!(
        "SELECT COUNT(*) AS records, COALESCE(SUM(LENGTH(CAST(\"values\" AS BLOB))), 0) AS bytes
        FROM records WHERE list_id = {list_id} AND (deleted_at IS NOT NULL) = {deleted}"
    )
    .select_as()
    .await?;

    Ok(size.into_iter().next().unwrap_or_default())
}

/// Delete records someone saw. For a while they can be brought back.
pub async fn remove(list: &List, seen: &[Seen]) -> laravel::Result<Result<(), Refused>> {
    remove_in(&new_key(), list, seen).await
}

/// The same, with a key for everything that belongs together. See `Record::deleted_in`.
pub async fn remove_in(deletion: &str, list: &List, seen: &[Seen]) -> laravel::Result<Result<(), Refused>> {
    let removed = db::transaction(async |_tx| {
        let mut records = Vec::with_capacity(seen.len());

        for one in seen {
            match look_up(list, *one).await? {
                Ok(record) => records.push(record),
                Err(refused) => return Ok(Err(refused)),
            }
        }

        put_away(list, &records, deletion).await
    })
    .await?;

    if removed.is_ok() {
        announce(list).await?;
    }

    Ok(removed)
}

/// Mark records as deleted, unless something that can still come back would have to go for them.
async fn put_away(list: &List, records: &[Record], deletion: &str) -> laravel::Result<Result<(), Refused>> {
    forget_old(Some(list)).await?;

    let mut deleted = size(list, true).await?;

    for record in records {
        deleted.records += 1;
        deleted.bytes += bytes_of(&record.values.0)?;
    }

    if deleted.records > MAX_DELETED || deleted.bytes > MAX_DELETED_BYTES {
        return refuse(
            "Nothing was deleted. What's deleted from a list can come back for 30 days, and there's no room to \
             keep more of it. Try again once the first of it is gone.",
        );
    }

    let ids = records.iter().map(|record| record.id);

    update!(Record::query().filter(Record::id.is_in(ids)) {
        deleted_at: Some(laravel::now().timestamp()),
        deleted_in: Some(deletion.to_owned()),
    })
    .await?;

    Ok(Ok(()))
}

pub fn new_key() -> String {
    laravel::str::uuid7().to_string()
}

/// Drop what was deleted too long ago, from every list. Runs once a day.
pub async fn forget_deleted() -> laravel::Result<()> {
    forget_old(None).await
}

async fn forget_old(list: Option<&List>) -> laravel::Result<()> {
    let old = Record::query().filter(Record::deleted_at.le(kept_since()));

    match list {
        Some(list) => old.filter(Record::list_id.eq(list.id)),
        None => old,
    }
    .delete()
    .await?;

    Ok(())
}

/// Whatever was deleted later than this can come back.
fn kept_since() -> Timestamp {
    laravel::now().timestamp() - KEPT_DELETED
}

/// Bring back a deleted record as it was. Doing it twice changes nothing.
pub async fn restore(list: &List, id: u64) -> laravel::Result<Result<(), Refused>> {
    let restored = db::transaction(async |_tx| {
        let record = Record::query()
            .filter(Record::id.eq(id))
            .filter(Record::list_id.eq(list.id))
            .first()
            .await?;

        match record {
            Some(record) if record.deleted_at.is_none() => Ok(Ok(())),
            Some(record) if record.deleted_at.is_some_and(|at| at > kept_since()) => {
                bring_back(list, vec![record]).await
            }
            _ => Ok(Err(Refused::Gone(id))),
        }
    })
    .await?;

    if restored.is_ok() {
        announce(list).await?;
    }

    Ok(restored)
}

/// Bring back everything that was deleted together and is still gone. All of it, or nothing.
pub async fn restore_all(list: &List, deletion: &str) -> laravel::Result<Result<(), Refused>> {
    let restored = db::transaction(async |_tx| {
        let records = Record::query()
            .filter(Record::list_id.eq(list.id))
            .filter(Record::deleted_in.eq(deletion))
            .filter(Record::deleted_at.gt(kept_since()))
            .get()
            .await?;

        bring_back(list, records).await
    })
    .await?;

    if restored.is_ok() {
        announce(list).await?;
    }

    Ok(restored)
}

async fn bring_back(list: &List, records: Vec<Record>) -> laravel::Result<Result<(), Refused>> {
    let mut whole = size(list, false).await?;

    for record in &records {
        whole.records += 1;
        whole.bytes += bytes_of(&record.values.0)?;
    }

    if let Some(refused) = no_room(whole) {
        return Ok(Err(refused));
    }

    for mut record in records {
        update!(record {
            deleted_at: None::<Timestamp>,
            deleted_in: None::<String>,
            version: record.version + 1,
        })
        .await?;
    }

    Ok(Ok(()))
}

/// What one run or one click deleted, as a list's page shows it.
#[derive(Debug, Serialize)]
pub struct Deletion {
    /// Nothing for a single record from before this was kept.
    id: Option<String>,
    deleted_at: Option<Timestamp>,
    /// How many can come back, of which `records` has the first ones.
    count: usize,
    records: Vec<DeletedRecord>,
}

#[derive(Debug, Serialize)]
pub struct DeletedRecord {
    id: u64,
    title: String,
}

/// What can still be brought back, the last deletion first.
pub async fn deletions(list: &List) -> laravel::Result<Vec<Deletion>> {
    let mut deletions: Vec<Deletion> = Vec::new();
    let mut places: HashMap<String, usize> = HashMap::new();

    for record in deleted(list).await? {
        let place = record.deleted_in.as_ref().and_then(|id| places.get(id).copied());
        let place = match place {
            Some(place) => place,
            None if deletions.len() == SHOWN_DELETIONS => continue,
            None => {
                let place = deletions.len();

                if let Some(id) = &record.deleted_in {
                    places.insert(id.clone(), place);
                }

                deletions.push(Deletion {
                    id: record.deleted_in.clone(),
                    deleted_at: record.deleted_at,
                    count: 0,
                    records: Vec::new(),
                });

                place
            }
        };
        let deletion = &mut deletions[place];
        deletion.count += 1;

        if deletion.records.len() < SHOWN_IN_DELETION {
            deletion.records.push(DeletedRecord {
                id: record.id,
                title: record.title(list),
            });
        }
    }

    Ok(deletions)
}

/// What a file added lately.
#[derive(Debug, Serialize, db::FromRow)]
pub struct Import {
    id: String,
    added_at: Timestamp,
    /// How many of its records are still there.
    records: u64,
}

pub async fn imports(list: &List) -> laravel::Result<Vec<Import>> {
    let (list_id, since) = (list.id, kept_since());

    db::query!(
        "SELECT imported_in AS id, MIN(created_at) AS added_at, COUNT(*) AS records FROM records
        WHERE list_id = {list_id} AND deleted_at IS NULL AND imported_in IS NOT NULL AND created_at > {since}
        GROUP BY imported_in ORDER BY added_at DESC, imported_in DESC LIMIT {SHOWN_IMPORTS}"
    )
    .select_as()
    .await
}

/// Take out everything a file added, also what someone changed since. Like any other deletion, it can be
/// brought back.
pub async fn undo_import(list: &List, import: &str) -> laravel::Result<Result<(), Refused>> {
    let undone = db::transaction(async |_tx| {
        let records = Record::query()
            .filter(Record::list_id.eq(list.id))
            .filter(Record::imported_in.eq(import))
            .filter(Record::deleted_at.is_null())
            .get()
            .await?;

        put_away(list, &records, &new_key()).await
    })
    .await?;

    if undone.is_ok() {
        announce(list).await?;
    }

    Ok(undone)
}

fn refuse<T>(reason: impl Into<String>) -> laravel::Result<Result<T, Refused>> {
    Ok(Err(Refused::Other(reason.into())))
}

/// Whatever shows this list reads it again.
async fn announce(list: &List) -> laravel::Result<()> {
    laravel::resolve::<Feed>().await?.list_changed(list.space_id, list.id);

    Ok(())
}
