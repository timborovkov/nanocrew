use std::sync::{Arc, Mutex, PoisonError};

use laravel::ai::{Attachment, AttachmentSource, ContentPart, Message, Role};
use laravel::db;

use crate::actions::routines::Origin;
use crate::models::{Nano, Run, Trigger};

/// How many messages a nano gets of its conversation, besides what its routines did.
const MAX_MESSAGES: u64 = 100;

/// How much a nano gets of what its routines did: what a run was for, and what came of it.
const RUNS_PER_ROUTINE: u64 = 3;
const MAX_RUNS: u64 = 10;

/// The conversation up to a run, for a nano that has routines. Their runs only take a small part of
/// it, so however many there are, they never push out what the owner said.
pub struct Earlier {
    messages: Vec<Message>,
    /// How many of the run's own messages the framework should load.
    pub own: usize,
    /// How many messages it loads that are in here already.
    twice: usize,
}

/// Hands the conversation to the first step of a run. It's only known once the run has begun.
#[derive(Clone, Default)]
pub struct Slot(Arc<Mutex<Option<Earlier>>>);

impl Slot {
    pub fn fill(&self, earlier: Earlier) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(earlier);
    }

    pub fn take(&self) -> Option<Earlier> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).take()
    }
}

impl Earlier {
    pub fn before(self, loaded: &[Message]) -> Vec<Message> {
        let own = loaded.iter().skip(self.twice).cloned();

        self.messages.into_iter().chain(own).collect()
    }
}

#[derive(db::FromRow)]
struct Row {
    id: u64,
    role: String,
    content: String,
    payload: String,
}

/// What came before a run. Empty if the nano has no routine runs, because then the framework
/// loads the right messages by itself.
pub async fn before(nano: &Nano, run: &Run) -> laravel::Result<Option<Earlier>> {
    let any = Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .filter(Run::trigger.eq(Trigger::Routine))
        .exists()
        .await?;

    if !any {
        return Ok(None);
    }

    let (conversation_id, run_id) = (nano.conversation_id.as_str(), run.id);
    let start = db::query!(
        "SELECT MIN(id) FROM agent_conversation_messages
        WHERE conversation_id = {conversation_id} AND json_extract(meta, '$.run_id') = {run_id}"
    )
    .scalar::<Option<u64>>()
    .await?
    .flatten();

    let own = match start {
        Some(start) => {
            db::table("agent_conversation_messages")
                .filter(db::col("conversation_id").eq(conversation_id))
                .filter(db::col("id").ge(start))
                .count()
                .await?
        }
        None => 0,
    };
    // The framework always loads one, even if none of them are the run's own...
    let twice = if own == 0 { last_is_loaded(nano).await? } else { 0 };
    let end = start.unwrap_or(i64::MAX as u64);

    let mut rows = said(nano, end, MAX_MESSAGES.saturating_sub(own)).await?;
    rows.extend(what_routines_did(nano, end).await?);
    rows.sort_by_key(|row| row.id);

    let mut messages = Vec::with_capacity(rows.len());

    for row in rows {
        messages.push(match row.role.as_str() {
            "summary" => Message::assistant(row.content),
            _ => with_images(serde_json::from_str(&row.payload)?).await,
        });
    }

    Ok(Some(Earlier {
        messages,
        own: usize::try_from(own)?,
        twice,
    }))
}

/// The framework leaves out the result of a tool when it hasn't loaded the call.
async fn last_is_loaded(nano: &Nano) -> laravel::Result<usize> {
    let role = db::table("agent_conversation_messages")
        .filter(db::col("conversation_id").eq(nano.conversation_id.as_str()))
        .order_by(db::col("id").desc())
        .value::<String>("role")
        .await?;

    Ok(usize::from(role.is_some_and(|role| role != "tool")))
}

/// The last messages that don't belong to a routine, oldest first.
async fn said(nano: &Nano, end: u64, limit: u64) -> laravel::Result<Vec<Row>> {
    let conversation_id = nano.conversation_id.as_str();

    let mut rows: Vec<Row> = db::query!(
        "SELECT id, role, content, payload FROM agent_conversation_messages
        WHERE conversation_id = {conversation_id} AND id < {end} AND json_extract(meta, '$.routine') IS NULL
        ORDER BY id DESC LIMIT {limit}"
    )
    .select_as()
    .await?;

    rows.reverse();

    // Providers reject a result whose call was cut off...
    let first = rows.iter().position(|row| row.role != "tool").unwrap_or(rows.len());

    Ok(rows.split_off(first))
}

/// The instruction and the last words of each recent run that finished. As in `Transcript::load`,
/// the join and the `+` let the index find them.
async fn what_routines_did(nano: &Nano, end: u64) -> laravel::Result<Vec<Row>> {
    let (nano_id, conversation_id) = (nano.id, nano.conversation_id.as_str());

    db::query!(
        "WITH recent AS (
            SELECT id FROM (
                SELECT id, ROW_NUMBER() OVER (PARTITION BY routine_id ORDER BY id DESC) AS place
                FROM runs WHERE nano_id = {nano_id} AND trigger = 'routine' AND status = 'completed'
            ) WHERE place <= {RUNS_PER_ROUTINE} ORDER BY id DESC LIMIT {MAX_RUNS}
        ), said AS (
            SELECT MIN(messages.id) FILTER (WHERE role = 'user') AS asked,
                MAX(messages.id) FILTER (WHERE role = 'assistant' AND TRIM(content) != '') AS replied
            FROM recent CROSS JOIN agent_conversation_messages AS messages
            ON messages.conversation_id = {conversation_id}
            AND json_extract(messages.meta, '$.run_id') = +recent.id AND messages.id < {end}
            GROUP BY recent.id
        )
        SELECT messages.id, CASE messages.role WHEN 'assistant' THEN 'summary' ELSE messages.role END AS role,
            messages.content, messages.payload
        FROM said JOIN agent_conversation_messages AS messages ON messages.id IN (said.asked, said.replied)
        WHERE said.asked IS NOT NULL AND said.replied IS NOT NULL"
    )
    .select_as()
    .await
}

/// What a nano is working from. The runs are the ones it gets to see, and this one.
///
/// When something else can bring words from outside into a conversation, count that here too.
pub async fn origin(nano: &Nano, run: &Run) -> laravel::Result<Origin> {
    let nano_id = nano.id;

    let seen: bool = db::query!(
        "SELECT EXISTS (
            SELECT 1 FROM (
                SELECT id, webhook_bytes, written_after_outside,
                    ROW_NUMBER() OVER (PARTITION BY routine_id ORDER BY id DESC) AS place
                FROM runs WHERE nano_id = {nano_id} AND trigger = 'routine' AND status = 'completed'
            ) WHERE place <= {RUNS_PER_ROUTINE} AND (webhook_bytes IS NOT NULL OR written_after_outside)
        )"
    )
    .scalar::<bool>()
    .await?
    .unwrap_or_default();

    Ok(Origin {
        in_routine: run.trigger == Trigger::Routine,
        after_outside: seen || run.brings_outside(),
    })
}

/// Saved messages only point to their images. One that can't be read is left out.
async fn with_images(mut message: Message) -> Message {
    let parts = std::mem::take(&mut message.content);

    for part in parts {
        match part {
            ContentPart::Attachment(image) if message.role == Role::User => match inline(&image).await {
                Ok(image) => message.content.push(ContentPart::Attachment(image)),
                Err(error) => laravel::report(error),
            },
            part => message.content.push(part),
        }
    }

    message
}

async fn inline(image: &Attachment) -> laravel::Result<Attachment> {
    let AttachmentSource::Storage { disk, path } = &image.source else {
        return Ok(image.clone());
    };
    let bytes = match disk {
        Some(disk) => laravel::storage::disk(disk)?.get(path).await?,
        None => laravel::storage::get(path).await?,
    };

    Ok(Attachment {
        filename: image.filename.clone(),
        ..Attachment::from_bytes(&bytes, &image.media_type)
    })
}
