//! What HTML artifacts remember: a part that everyone in the space and its guests share, and one for each person that nobody
//! else gets to see. It belongs to the artifact and not to one of its versions, so it outlives those.

use std::collections::{BTreeMap, HashMap, HashSet};

use laravel::db;
use laravel::model::{create, update};
use serde::Serialize;
use serde::de::IgnoredAny;

use crate::models::{ArtifactEntry, Nano, Page, PageGuest, PageKind, Person, User};
use crate::services::feed::{Audience, Feed, FeedEvent};

/// How long a key may be, and what one value may take.
pub const MAX_KEY_CHARS: usize = 200;
pub const MAX_VALUE_BYTES: usize = 64 * 1024;
/// How much an artifact may keep for everyone, and again for each person.
pub const MAX_ENTRIES: usize = 1_000;
pub const MAX_BYTES: usize = 512 * 1024;
/// How many entries can be saved together.
pub const MAX_CHANGES: usize = 100;

/// Which part of an artifact's data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Shared,
    /// Only ever for someone about themselves.
    Own(Owner),
}

/// Who has a part of their own: someone signed in, or a guest whose browser holds their token. Never anyone
/// that a request, a run or a nano names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    Person(Person),
    /// The id of a `PageGuest`.
    Guest(u64),
}

impl From<Person> for Owner {
    fn from(person: Person) -> Self {
        Self::Person(person)
    }
}

impl From<&User> for Owner {
    fn from(user: &User) -> Self {
        Self::Person(user.into())
    }
}

impl From<&PageGuest> for Owner {
    fn from(guest: &PageGuest) -> Self {
        Self::Guest(guest.id)
    }
}

/// What to do with one entry.
#[derive(Clone, Debug)]
pub struct Change {
    pub key: String,
    /// JSON, or nothing to delete it.
    pub value: Option<String>,
    /// The version they had in front of them, which is 0 if there was none. What's shared can't be saved
    /// without it.
    pub seen: Option<u64>,
}

/// Why nothing was saved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Someone changed the entry with this key first.
    Stale(String),
    /// There's no room for more.
    Full,
    Other(String),
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Stale(key) => write!(
                f,
                "“{key}” isn't as you saw it any more. Read it again, then change it. Nothing was saved."
            ),
            Self::Full => write!(
                f,
                "There's no room for that. An artifact keeps up to {MAX_ENTRIES} entries and {} KB for everyone, and \
                 as much again for each person. Nothing was saved.",
                MAX_BYTES / 1024
            ),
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

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Saved {
    pub value: String,
    pub version: u64,
}

/// What an open artifact gets to see: what everyone shares, and what's this person's own.
#[derive(Debug, Serialize)]
pub struct Data {
    /// Whose it is, because an answer can come when another artifact is open already.
    page: u64,
    shared: BTreeMap<String, Saved>,
    mine: BTreeMap<String, Saved>,
    /// When it was read, in milliseconds. An answer that was overtaken by a newer one is told by this.
    as_of: i64,
}

/// Only HTML has any.
pub async fn load(page: &Page, owner: impl Into<Owner>) -> laravel::Result<Option<Data>> {
    if page.kind != PageKind::Html {
        return Ok(None);
    }

    let as_of = laravel::now().timestamp().as_millisecond();

    Ok(Some(Data {
        page: page.id,
        shared: entries(page, Part::Shared).await?,
        mine: entries(page, Part::Own(owner.into())).await?,
        as_of,
    }))
}

pub async fn entries(page: &Page, part: Part) -> laravel::Result<BTreeMap<String, Saved>> {
    let found = query(page, part).get().await?;

    Ok(found
        .into_iter()
        .map(
            |ArtifactEntry {
                 key, value, version, ..
             }| (key, Saved { value, version }),
        )
        .collect())
}

/// Save some entries, all of them or none. Gives back the version that each has now, which is 0 for a deleted one.
pub async fn save(page: &Page, part: Part, changes: Vec<Change>) -> laravel::Result<Result<Vec<u64>, Refused>> {
    if let Err(refused) = check(page, part, &changes) {
        return Ok(Err(refused));
    }

    let saved = db::transaction(async |_tx| {
        let mut known: HashMap<String, ArtifactEntry> = query(page, part)
            .get()
            .await?
            .into_iter()
            .map(|entry| (entry.key.clone(), entry))
            .collect();
        let before: usize = known.values().map(|entry| size(&entry.key, &entry.value)).sum();
        let (mut count, mut bytes) = (known.len(), before);

        // Everything is checked before anything is written...
        for change in &changes {
            let old = known.get(&change.key);

            if change
                .seen
                .is_some_and(|seen| seen != old.map_or(0, |entry| entry.version))
            {
                return Ok(Err(Refused::Stale(change.key.clone())));
            }

            if let Some(old) = old {
                count -= 1;
                bytes -= size(&old.key, &old.value);
            }

            if let Some(value) = &change.value {
                count += 1;
                bytes += size(&change.key, value);
            }
        }

        // It can always get smaller...
        if (count > MAX_ENTRIES && count > known.len()) || (bytes > MAX_BYTES && bytes > before) {
            return Ok(Err(Refused::Full));
        }

        let now = u64::try_from(laravel::now().timestamp().as_millisecond()).unwrap_or_default();
        let mut versions = Vec::with_capacity(changes.len());
        let mut any_changed = false;

        for Change { key, value, .. } in changes {
            versions.push(match (known.remove(&key), value) {
                (Some(old), Some(value)) if old.value == value => old.version,
                (Some(mut old), Some(value)) => {
                    let version = now.max(old.version + 1);
                    update!(old { value, version }).await?;
                    any_changed = true;

                    version
                }
                (None, Some(value)) => {
                    let (user_id, guest_id) = part.ids();
                    // Above any it had before it was deleted...
                    create!(ArtifactEntry {
                        page_id: page.id,
                        user_id,
                        guest_id,
                        key,
                        value,
                        version: now,
                        ..
                    })
                    .await?;
                    any_changed = true;

                    now
                }
                (Some(old), None) => {
                    old.delete().await?;
                    any_changed = true;

                    0
                }
                (None, None) => 0,
            });
        }

        Ok(Ok((versions, any_changed)))
    })
    .await?;

    let (versions, any_changed) = match saved {
        Ok(saved) => saved,
        Err(refused) => return Ok(Err(refused)),
    };

    if any_changed {
        announce(page, part).await?;
    }

    Ok(Ok(versions))
}

/// Delete all of one part.
pub async fn clear(page: &Page, part: Part) -> laravel::Result<()> {
    query(page, part).delete().await?;

    announce(page, part).await
}

/// For someone who leaves a space. What they shared stays.
pub async fn forget(person: Person, space_id: u64) -> laravel::Result<()> {
    ArtifactEntry::query()
        .filter(ArtifactEntry::user_id.eq(person.id()))
        .filter(db::raw!(
            "page_id IN (
                SELECT pages.id FROM pages JOIN nanos ON nanos.id = pages.nano_id WHERE nanos.space_id = {space_id}
            )"
        ))
        .delete()
        .await?;

    Ok(())
}

impl Part {
    /// The user and the guest it's for.
    fn ids(self) -> (Option<u64>, Option<u64>) {
        match self {
            Self::Shared => (None, None),
            Self::Own(Owner::Person(person)) => (Some(person.id()), None),
            Self::Own(Owner::Guest(id)) => (None, Some(id)),
        }
    }
}

fn query(page: &Page, part: Part) -> db::Builder<ArtifactEntry> {
    let query = ArtifactEntry::query().filter(ArtifactEntry::page_id.eq(page.id));

    match part {
        Part::Shared => query
            .filter(ArtifactEntry::user_id.is_null())
            .filter(ArtifactEntry::guest_id.is_null()),
        Part::Own(Owner::Person(person)) => query.filter(ArtifactEntry::user_id.eq(person.id())),
        Part::Own(Owner::Guest(id)) => query.filter(ArtifactEntry::guest_id.eq(id)),
    }
}

/// What can be told without looking at what's there.
fn check(page: &Page, part: Part, changes: &[Change]) -> Result<(), Refused> {
    let other = |reason: String| Err(Refused::Other(reason));

    if page.kind != PageKind::Html {
        return other("Only HTML artifacts remember things.".to_owned());
    }

    if changes.is_empty() || changes.len() > MAX_CHANGES {
        return other(format!("Save 1 to {MAX_CHANGES} entries at a time."));
    }

    let mut met = HashSet::new();

    for Change { key, value, seen } in changes {
        if key.is_empty() || key.chars().count() > MAX_KEY_CHARS {
            return other(format!("A key has 1 to {MAX_KEY_CHARS} characters."));
        }

        if !met.insert(key) {
            return other(format!("Change “{key}” only once at a time."));
        }

        if part == Part::Shared && seen.is_none() {
            return other(format!("Say which version of “{key}” you saw, or 0 if there was none."));
        }

        let Some(value) = value else { continue };

        if value.len() > MAX_VALUE_BYTES {
            return other(format!("One entry has room for {} KB.", MAX_VALUE_BYTES / 1024));
        }

        // Without reading it, because half of an emoji is fine in JavaScript, but not here...
        if serde_json::from_str::<IgnoredAny>(value).is_err() {
            return other(format!("The value of “{key}” isn't JSON."));
        }
    }

    Ok(())
}

const fn size(key: &str, value: &str) -> usize {
    key.len() + value.len()
}

/// Only who can see it hears that there's something new.
async fn announce(page: &Page, part: Part) -> laravel::Result<()> {
    let audience = match part {
        Part::Shared => Audience::Space(Nano::find_or_fail(page.nano_id).await?.space_id),
        Part::Own(Owner::Person(person)) => Audience::Person(person),
        Part::Own(Owner::Guest(id)) => Audience::Guest(id),
    };

    let page_id = page.id;

    // A guest's change is part of a longer transaction...
    db::after_commit(async move || {
        laravel::resolve::<Feed>()
            .await?
            .publish(audience, FeedEvent::ArtifactDataChanged { page_id });

        Ok(())
    })
    .await
}
