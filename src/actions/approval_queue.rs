//! Everything that waits for someone's OK, wherever their nanos ask it, to go through in one place.
//!
//! It only gathers. Each card is the one its chat shows, and is answered the same way.

use std::collections::HashMap;

use laravel::db;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::actions::chats::{self, Card};
use crate::actions::guest_chats::{self, Visitor};
use crate::actions::{groups, previews, spaces};
use crate::models::{Group, Nano, Person, Run};

/// Enough to see what it's about. The chat has the rest.
const SAID_CHARS: usize = 600;

/// One card, and what its chat would say around it.
#[derive(Serialize)]
pub struct Waiting {
    nano: Asker,
    card: Card,
    /// How many other calls in the same step wait for the answer.
    held: usize,
    /// What the nano said along with it, in plain words.
    said: String,
    /// The group it's asked in, or None for the nano's own chat.
    group: Option<Place>,
    /// The space it's in, for someone who's in several.
    space: Option<String>,
    routine: Option<String>,
    /// The guest who wrote to the nano, if it's for one.
    guest: Option<Visitor>,
    /// Since when it's been waiting.
    since: Timestamp,
}

#[derive(Serialize)]
struct Asker {
    id: u64,
    name: String,
    color: String,
    glyph: u32,
    picture: Option<String>,
    /// Whether others in its space use it too.
    is_shared: bool,
}

#[derive(Serialize)]
struct Place {
    id: u64,
    name: String,
}

/// What this person's nanos wait for, in all of their spaces, the longest wait first.
pub async fn load(person: impl Into<Person>) -> laravel::Result<Vec<Waiting>> {
    let person = person.into();
    let mut runs = Run::query().filter(Run::id.is_in(ids_of(person).await?)).get().await?;

    if runs.is_empty() {
        return Ok(Vec::new());
    }

    // It moves to the end again when it asks something else...
    runs.sort_by_key(|run| (run.waiting_since.unwrap_or(run.created_at), run.id));

    let nanos: HashMap<u64, Nano> = spaces::nanos_of(person)
        .await?
        .into_iter()
        .map(|nano| (nano.id, nano))
        .collect();
    let spaces = spaces::of(person).await?;
    let mut shared = HashMap::new();
    let mut waiting = Vec::new();

    for space in &spaces {
        shared.insert(space.id, spaces::is_shared(space.id).await?);
    }

    for run in runs {
        let Some(nano) = nanos.get(&run.nano_id) else {
            continue;
        };
        let Some(present) = groups::present(nano, run.conversation()).await? else {
            continue;
        };
        let Some(asked) = chats::asked(&present, &run).await? else {
            continue;
        };
        let group = match run.group_id {
            Some(id) => Group::find(id).await?,
            None => None,
        };

        waiting.push(Waiting {
            nano: Asker {
                id: nano.id,
                name: nano.name.clone(),
                color: nano.color.clone(),
                glyph: nano.glyph,
                picture: nano.picture.clone(),
                is_shared: shared.get(&nano.space_id).copied().unwrap_or(true),
            },
            card: asked.card,
            held: asked.held,
            said: shortened(&previews::plain(&asked.said)),
            group: group.map(|group| Place {
                id: group.id,
                name: group.name,
            }),
            space: spaces
                .iter()
                .find(|space| space.id == nano.space_id && spaces.len() > 1)
                .map(|space| space.name.clone()),
            since: run.waiting_since.unwrap_or(run.created_at),
            guest: guest_chats::visitor(run.guest_id).await?,
            routine: run.routine_name,
        });
    }

    Ok(waiting)
}

/// How many there are, for the sidebar of every page.
pub async fn count(person: impl Into<Person>) -> laravel::Result<usize> {
    Ok(ids_of(person.into()).await?.len())
}

/// The runs that wait for this person, in spaces they're still in. The index `waiting_runs` has the same conditions.
async fn ids_of(person: Person) -> laravel::Result<Vec<u64>> {
    #[derive(db::FromRow)]
    struct Row {
        id: u64,
    }

    let person_id = person.id();
    let rows: Vec<Row> = db::query!(
        "SELECT id FROM runs WHERE status = 'waiting' AND waits_in IS NOT NULL AND user_id = {person_id}
            AND nano_id IN (
                SELECT nanos.id FROM nanos
                JOIN space_members ON space_members.space_id = nanos.space_id AND space_members.user_id = {person_id}
                JOIN spaces ON spaces.id = nanos.space_id AND spaces.deleted_at IS NULL
            )"
    )
    .select_as()
    .await?;

    Ok(rows.into_iter().map(|row| row.id).collect())
}

fn shortened(text: &str) -> String {
    match text.char_indices().nth(SAID_CHARS) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
        None => text.to_owned(),
    }
}
