use std::collections::HashMap;

use laravel::db;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::actions::{chat_reads, pins, previews, runs, side_chats};
use crate::models::{Nano, Person, Room, Run, RunStatus, Trigger};

const PREVIEW_CHARS: usize = 120;

/// Enough of a message to find that many words in.
const READ_CHARS: usize = 1_000;

/// One nano in the sidebar.
#[derive(Serialize)]
pub struct Member {
    id: u64,
    name: String,
    role: String,
    color: String,
    glyph: u32,
    picture: Option<String>,
    status: Status,
    /// The start of the latest message.
    preview: String,
    /// When that was.
    at: Option<Timestamp>,
    /// When something last happened in its chat, or when it was hired. The list goes by this.
    used_at: Timestamp,
    /// Where it is among what they pinned, if they did.
    pinned: Option<u32>,
    /// Whether it finished something they haven't looked at yet.
    unread: bool,
    /// The other chats people opened with it. Its main one isn't among them.
    chats: Vec<side_chats::Entry>,
}

/// One nano set aside, in the shelf below the crew.
#[derive(Serialize)]
pub struct Archived {
    id: u64,
    name: String,
    color: String,
    glyph: u32,
    picture: Option<String>,
}

/// What a chat in the sidebar is up to.
#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Ready,
    Working,
    /// For an answer from whoever is looking.
    Waiting,
    /// All it waits for is that its owner uses its browser.
    Takeover,
}

impl Status {
    /// What these unfinished runs come to, for whoever is looking.
    pub fn of<'a>(unfinished: impl IntoIterator<Item = &'a Run>, viewer: Person) -> Self {
        let mut found = Self::Ready;
        // Someone else's card doesn't keep it from working...
        let unfinished = unfinished
            .into_iter()
            .filter(|run| run.status != RunStatus::Waiting || Person::from(*run) == viewer);

        for run in unfinished {
            found = match (run.status, found) {
                (RunStatus::Waiting, Self::Waiting) => Self::Waiting,
                (RunStatus::Waiting, _) if run.only_wants_takeover() => Self::Takeover,
                (RunStatus::Waiting, _) => Self::Waiting,
                (_, Self::Ready) => Self::Working,
                (_, found) => found,
            };
        }

        found
    }
}

#[derive(db::FromRow)]
struct Latest {
    conversation_id: String,
    role: String,
    content: String,
    /// The nano whose words these are, if another one sent them.
    sender: Option<String>,
    routine: Option<String>,
    created_at: Timestamp,
}

impl Latest {
    fn preview(&self) -> String {
        if let Some(sender) = &self.sender {
            return format!("Message from {sender}");
        }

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
    let pins = pins::of(viewer).await?;
    let unread = chat_reads::unread_nanos(space_id, viewer).await?;
    let mut chats = side_chats::listed(space_id, &unfinished, viewer).await?;

    // Looks back from the end of each chat, because a chat can hold years of messages...
    let latest: Vec<Latest> = db::query!(
        "SELECT latest.conversation_id, latest.role, latest.created_at,
            COALESCE(json_extract(latest.meta, '$.picked'), latest.content) AS content,
            json_extract(latest.meta, '$.routine') AS routine,
            CASE json_extract(latest.meta, '$.trigger') WHEN 'answer' THEN exchanges.asked_name ELSE exchanges.asker_name END AS sender
        FROM agent_conversation_messages AS latest
        LEFT JOIN exchanges ON latest.role = 'user' AND exchanges.id = json_extract(latest.meta, '$.exchange_id')
        WHERE latest.id IN (
            SELECT (
                SELECT messages.id FROM agent_conversation_messages AS messages
                WHERE messages.conversation_id = nanos.conversation_id
                    AND json_extract(messages.meta, '$.quiet') IS NULL
                    AND messages.role IN ('user', 'assistant')
                    AND NOT (messages.role = 'user' AND json_extract(messages.meta, '$.trigger') IS 'learning')
                    AND TRIM(COALESCE(json_extract(messages.meta, '$.picked'), messages.content), ' .*_`~#>' || char(10)) NOT IN ('', 'NO_RESPONSE')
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
            // The chat only has a message once its nano gets to it...
            let written = unfinished
                .iter()
                .filter(|run| run.nano_id == nano.id && Trigger::WRITTEN.contains(&run.trigger))
                .map(|run| run.created_at);
            let chats = chats.remove(&nano.id).unwrap_or_default();
            let used_at = written
                .chain(chats.iter().filter_map(side_chats::Entry::used_at))
                .chain(latest.as_ref().map(|message| message.created_at))
                .fold(nano.created_at, Ord::max);
            // A group and another chat show what waits for the owner there...
            let runs = unfinished
                .iter()
                .filter(|run| run.nano_id == nano.id && run.is_nanos_own())
                .filter(|run| run.room == Room::MAIN || run.status != RunStatus::Waiting);

            Member {
                id: nano.id,
                name: nano.name,
                role: nano.role,
                color: nano.color,
                glyph: nano.glyph,
                picture: nano.picture,
                status: Status::of(runs, viewer),
                pinned: pins.nano(nano.id),
                unread: unread.contains(&nano.id),
                at: latest.as_ref().map(|message| message.created_at),
                used_at,
                chats,
                preview: latest.map_or_else(String::new, |message| message.preview()),
            }
        })
        .collect())
}

/// Whether anyone works in a space, for a page that only asks that.
pub async fn has_any(space_id: u64) -> laravel::Result<bool> {
    Nano::query()
        .filter(Nano::space_id.eq(space_id))
        .filter(Nano::archived_at.is_null())
        .exists()
        .await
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
            picture: nano.picture,
        })
        .collect())
}
