use std::collections::HashMap;

use laravel::db;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::actions::{previews, runs};
use crate::models::{Color, Nano, Person, Run, RunStatus};

const PREVIEW_CHARS: usize = 120;

/// Enough of a message to find that many words in.
const READ_CHARS: usize = 1_000;

/// One nano in the sidebar.
#[derive(Serialize)]
pub struct Member {
    id: u64,
    name: String,
    role: String,
    color: Color,
    glyph: u32,
    status: Status,
    /// The start of the latest message.
    preview: String,
    /// When that was.
    at: Option<Timestamp>,
}

/// One nano set aside, in the shelf below the crew.
#[derive(Serialize)]
pub struct Archived {
    id: u64,
    name: String,
    color: Color,
    glyph: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Ready,
    Working,
    /// For an answer from whoever is looking.
    Waiting,
}

impl Status {
    fn of(nano_id: u64, unfinished: &[Run], viewer: Person) -> Self {
        // Someone else's card doesn't keep it from working...
        let is_own = |run: &Run| Person::from(run) == viewer;
        let mut runs = unfinished
            .iter()
            .filter(|run| run.nano_id == nano_id && (run.status != RunStatus::Waiting || is_own(run)))
            .peekable();

        if runs.peek().is_none() {
            Self::Ready
        } else if runs.any(|run| run.status == RunStatus::Waiting) {
            Self::Waiting
        } else {
            Self::Working
        }
    }
}

#[derive(db::FromRow)]
struct Latest {
    conversation_id: String,
    role: String,
    content: String,
    routine: Option<String>,
    created_at: Timestamp,
}

impl Latest {
    fn preview(&self) -> String {
        // Nobody wrote its instruction as a message...
        if let Some(name) = self.routine.as_ref().filter(|_| self.role == "user") {
            return format!("Routine started: {name}");
        }

        let start: String = self.content.chars().take(READ_CHARS).collect();
        // Only a nano's words are shown as Markdown in the chat...
        let start = if self.role == "assistant" {
            previews::plain(&start)
        } else {
            start
        };

        start.chars().take(PREVIEW_CHARS).collect()
    }
}

pub async fn load(space_id: u64, viewer: impl Into<Person>) -> laravel::Result<Vec<Member>> {
    let viewer = viewer.into();
    let nanos = Nano::query()
        .filter(Nano::space_id.eq(space_id))
        .filter(Nano::archived_at.is_null())
        .order_by(Nano::id.asc())
        .get()
        .await?;

    let ids: Vec<u64> = nanos.iter().map(|nano| nano.id).collect();
    let unfinished = runs::unfinished(ids).await?;

    // Looks back from the end of each chat, because a chat can hold years of messages...
    let latest: Vec<Latest> = db::query!(
        "SELECT conversation_id, role, content, json_extract(meta, '$.routine') AS routine, created_at
        FROM agent_conversation_messages WHERE id IN (
            SELECT (
                SELECT messages.id FROM agent_conversation_messages AS messages
                WHERE messages.conversation_id = nanos.conversation_id
                    AND messages.role IN ('user', 'assistant') AND messages.content != ''
                ORDER BY messages.id DESC LIMIT 1
            ) FROM nanos WHERE nanos.space_id = {space_id}
        )"
    )
    .select_as()
    .await?;
    let mut latest: HashMap<_, _> = latest
        .into_iter()
        .map(|message| (message.conversation_id.clone(), message))
        .collect();

    Ok(nanos
        .into_iter()
        .map(|nano| {
            let latest = latest.remove(&nano.conversation_id);

            Member {
                id: nano.id,
                name: nano.name,
                role: nano.role,
                color: nano.color,
                glyph: nano.glyph,
                status: Status::of(nano.id, &unfinished, viewer),
                at: latest.as_ref().map(|message| message.created_at),
                preview: latest.map_or_else(String::new, |message| message.preview()),
            }
        })
        .collect())
}

pub async fn archived(space_id: u64) -> laravel::Result<Vec<Archived>> {
    let nanos = Nano::query()
        .filter(Nano::space_id.eq(space_id))
        .filter(!Nano::archived_at.is_null())
        .order_by(Nano::archived_at.desc())
        .get()
        .await?;

    Ok(nanos
        .into_iter()
        .map(|nano| Archived {
            id: nano.id,
            name: nano.name,
            color: nano.color,
            glyph: nano.glyph,
        })
        .collect())
}
