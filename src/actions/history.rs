use std::fmt::Write;
use std::sync::{Arc, Mutex, PoisonError};

use laravel::ai::{Attachment, AttachmentSource, ContentPart, Message, Role, ToolCall};
use laravel::db;
use laravel::model::update;

use crate::actions::transcripts::interrupted;
use crate::actions::{approvals, unread_tools};
use crate::models::{Nano, Run, RunStatus, Trigger};

/// How many messages a nano gets of its conversation, besides what its routines did.
const MAX_MESSAGES: u64 = 100;

/// How many of them drop out at a time. With one at a time, the conversation would start somewhere else
/// in each run, and no provider could use its cache. A run's own message stays in sight until its last
/// step, because at least 81 are left.
const DROPPED_AT_ONCE: u64 = 20;

/// How much a nano gets of what its routines did: what a run was for, and what came of it.
const RUNS_PER_ROUTINE: u64 = 3;
const MAX_RUNS: u64 = 10;

/// How much it gets of what a run had started when it was cut off.
const MAX_CALLS: usize = 20;
const MAX_ARGUMENTS: usize = 500;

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

        complete(self.messages.into_iter().chain(own))
    }
}

/// Leave out every result whose call isn't there, and answer every call without a result. Providers
/// reject both. Only for a history in which nothing is still going.
pub fn complete(messages: impl IntoIterator<Item = Message>) -> Vec<Message> {
    let mut open: Vec<ToolCall> = Vec::new();
    let mut kept = Vec::new();

    for mut message in messages {
        if message.role != Role::Tool {
            kept.extend(cut_off(&mut open));
        }

        message.content.retain(|part| match part {
            ContentPart::ToolResult(result) => {
                let call = open.iter().position(|call| call.id == result.id);

                call.map(|call| open.remove(call)).is_some()
            }
            _ => true,
        });

        if message.role == Role::Assistant {
            open = message.tool_calls().cloned().collect();
        }

        if message.role != Role::Tool || !message.content.is_empty() {
            kept.push(message);
        }
    }

    kept.extend(cut_off(&mut open));

    kept
}

fn cut_off(open: &mut Vec<ToolCall>) -> Option<Message> {
    let results: Vec<_> = open.drain(..).map(interrupted).collect();

    (!results.is_empty()).then(|| Message::tool_results(results))
}

#[derive(db::FromRow)]
struct Row {
    id: u64,
    role: String,
    content: String,
    payload: String,
}

/// How many of a conversation's messages to load.
fn in_sight(messages: u64) -> u64 {
    let too_many = messages.saturating_sub(MAX_MESSAGES);

    messages - too_many.next_multiple_of(DROPPED_AT_ONCE)
}

/// How many messages the framework should load by itself.
pub async fn latest(nano: &Nano) -> laravel::Result<usize> {
    let messages = db::table("agent_conversation_messages")
        .filter(db::col("conversation_id").eq(nano.conversation_id.as_str()))
        .count()
        .await?;

    Ok(usize::try_from(in_sight(messages))?)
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

    let conversation_id = nano.conversation_id.as_str();
    let start = start_of(nano, run).await?;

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

    let room = in_sight(count_said(nano, end).await? + own).saturating_sub(own);
    let mut rows = said(nano, end, room).await?;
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

/// Where a run's own messages begin, if it has any. The framework loads everything from there on.
///
/// A run that waited for its owner may have had a lot happen in between. Whatever routines did then
/// should stay as short as ever, and what was said shouldn't be more than usual. A routine's own
/// messages are only in there, and it never waits for long.
async fn start_of(nano: &Nano, run: &Run) -> laravel::Result<Option<u64>> {
    let (conversation_id, run_id) = (nano.conversation_id.as_str(), run.id);
    let first = db::query!(
        "SELECT MIN(id) FROM agent_conversation_messages
        WHERE conversation_id = {conversation_id} AND json_extract(meta, '$.run_id') = {run_id}"
    )
    .scalar::<Option<u64>>()
    .await?
    .flatten();

    let Some(first) = first.filter(|_| run.trigger != Trigger::Routine) else {
        return Ok(first);
    };

    if run.waiting_since.is_none() {
        return Ok(Some(first));
    }

    db::query!(
        "SELECT MIN(id) FROM (
            SELECT id FROM agent_conversation_messages
            WHERE conversation_id = {conversation_id} AND id >= {first} AND id > COALESCE((
                SELECT MAX(id) FROM agent_conversation_messages
                WHERE conversation_id = {conversation_id} AND json_extract(meta, '$.routine') IS NOT NULL
            ), 0)
            ORDER BY id DESC LIMIT {MAX_MESSAGES}
        )"
    )
    .scalar::<Option<u64>>()
    .await
    .map(Option::flatten)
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

async fn count_said(nano: &Nano, end: u64) -> laravel::Result<u64> {
    let conversation_id = nano.conversation_id.as_str();
    let count = db::query!(
        "SELECT COUNT(*) FROM agent_conversation_messages
        WHERE conversation_id = {conversation_id} AND id < {end} AND json_extract(meta, '$.routine') IS NULL"
    )
    .scalar::<u64>()
    .await?;

    Ok(count.unwrap_or_default())
}

/// The last messages that don't belong to a routine, oldest first.
async fn said(nano: &Nano, end: u64, limit: u64) -> laravel::Result<Vec<Row>> {
    let conversation_id = nano.conversation_id.as_str();

    db::query!(
        "SELECT id, role, content, payload FROM agent_conversation_messages
        WHERE conversation_id = {conversation_id} AND id < {end} AND json_extract(meta, '$.routine') IS NULL
        ORDER BY id DESC LIMIT {limit}"
    )
    .select_as()
    .await
}

/// The runs of routines that a nano gets to see, newest first. In a group, it sees none. Once a
/// routine is gone, only its name is left to tell them apart.
///
/// It steps from routine to routine in the index, because one with a busy webhook can have a great
/// many runs. `Transcript::load` does the same.
pub async fn recent_runs(nano: &Nano) -> laravel::Result<Vec<Run>> {
    let (nano_id, conversation_id) = (nano.id, nano.conversation_id.as_str());

    db::query!(
        "SELECT * FROM runs WHERE id IN (
            WITH RECURSIVE each(routine) AS (
                SELECT MIN(COALESCE(routine_id, routine_name)) FROM runs
                WHERE nano_id = {nano_id} AND trigger = 'routine'
                AND EXISTS (SELECT 1 FROM nanos WHERE id = {nano_id} AND conversation_id = {conversation_id})
                UNION ALL
                SELECT (
                    SELECT MIN(COALESCE(routine_id, routine_name)) FROM runs
                    WHERE nano_id = {nano_id} AND trigger = 'routine'
                    AND COALESCE(routine_id, routine_name) > each.routine
                ) FROM each WHERE each.routine IS NOT NULL
            )
            SELECT latest.id FROM each CROSS JOIN runs AS latest ON latest.id IN (
                SELECT id FROM runs WHERE nano_id = {nano_id} AND trigger = 'routine'
                AND COALESCE(routine_id, routine_name) = each.routine
                AND (status = 'completed' OR status IN ('failed', 'stopped') AND prompt_saved)
                ORDER BY id DESC LIMIT {RUNS_PER_ROUTINE}
            ) ORDER BY latest.id DESC LIMIT {MAX_RUNS}
        ) ORDER BY id DESC"
    )
    .select_as()
    .await
}

/// The instruction of each recent run and what came of it: its last words, or if it never got that
/// far, what it had started.
async fn what_routines_did(nano: &Nano, end: u64) -> laravel::Result<Vec<Row>> {
    let conversation_id = nano.conversation_id.as_str();
    let mut told = Vec::new();

    for run in recent_runs(nano).await? {
        let run_id = run.id;
        let mut rows: Vec<Row> = db::query!(
            "SELECT id, role, content, payload FROM agent_conversation_messages
            WHERE conversation_id = {conversation_id} AND json_extract(meta, '$.run_id') = {run_id} AND id < {end}
            ORDER BY id"
        )
        .select_as()
        .await?;

        let (Some(asked), Some(last)) = (
            rows.iter().position(|row| row.role == "user"),
            rows.last().map(|row| row.id),
        ) else {
            continue;
        };
        let reply = rows
            .iter()
            .rfind(|row| row.role == "assistant" && !row.content.trim().is_empty())
            .filter(|_| run.status == RunStatus::Completed);
        let (id, content) = match reply {
            Some(reply) => (reply.id, reply.content.clone()),
            None => (last, cut_short(&run, &rows)?),
        };

        told.push(rows.swap_remove(asked));
        told.push(Row {
            id,
            role: "summary".to_owned(),
            content,
            payload: String::new(),
        });
    }

    Ok(told)
}

/// What a run without an answer leaves behind. The nano has to know, or it says it never did
/// something, or does it twice.
fn cut_short(run: &Run, rows: &[Row]) -> laravel::Result<String> {
    let mut calls: Vec<(ToolCall, &str)> = Vec::new();

    for row in rows {
        let message: Message = serde_json::from_str(&row.payload)?;

        for part in message.content {
            match part {
                ContentPart::ToolCall(call) => calls.push((call, "no result, so it may have partly run")),
                ContentPart::ToolResult(result) => {
                    if let Some(call) = calls.iter_mut().rfind(|(call, _)| call.id == result.id) {
                        call.1 = match (result.denied, result.failed) {
                            (true, _) => "turned down, so it never ran",
                            (_, true) => "failed or was cut off, so it may have partly run",
                            _ => "finished",
                        };
                    }
                }
                _ => {}
            }
        }
    }

    let ended = match (run.status, &run.error) {
        (RunStatus::Stopped, _) => "was stopped before I was done.".to_owned(),
        (RunStatus::Failed, Some(error)) => format!("failed before I was done. {error}"),
        (RunStatus::Failed, None) => "failed before I was done.".to_owned(),
        _ => "ended without a reply.".to_owned(),
    };

    if calls.is_empty() {
        return Ok(format!("[This run {ended} I hadn't started anything.]"));
    }

    let left_out = calls.len().saturating_sub(MAX_CALLS);
    let mut told = format!("[This run {ended} What I had started, oldest first:");

    if left_out > 0 {
        write!(told, "\n- {left_out} more before these")?;
    }

    for (call, went) in &calls[left_out..] {
        let arguments = call.arguments.to_string();
        let short: String = arguments.chars().take(MAX_ARGUMENTS).collect();
        let more = if short.len() < arguments.len() { "…" } else { "" };

        write!(told, "\n- {} {short}{more}: {went}", call.name)?;
    }

    told.push_str("\nI should check what is done before I do any of it again.]");

    Ok(told)
}

/// Whether the runs of routines that a nano gets to see brought in words from outside, however long
/// ago that was, or were told about a connected tool that its owner still hasn't looked at.
pub async fn shows_outside(nano: &Nano) -> laravel::Result<bool> {
    let recent = recent_runs(nano).await?;
    let ids: Vec<_> = recent.iter().map(|run| run.id).collect();

    Ok(recent.iter().any(|run| run.outside) || unread_tools::were_told(&ids).await?)
}

/// Remember that a run may repeat words from outside that it could see, for when those are out of
/// sight: what a routine brought in, and for a routine's run also what the chat did.
///
/// For a routine's run, only what brought them in itself counts. If whatever may repeat them did too,
/// each would mark the next, and it would never end.
pub async fn note_outside(nano: &Nano, run: &mut Run) -> laravel::Result<()> {
    if run.outside {
        return Ok(());
    }

    let is_routine = run.trigger == Trigger::Routine;
    let recent = recent_runs(nano).await?;
    let mut in_sight: Vec<_> = recent.iter().map(|seen| seen.id).collect();

    if is_routine {
        in_sight.extend(approvals::chat_runs(nano).await?);
    }

    // These can still be looked at, so they don't count for good like the rest...
    unread_tools::carry_over(run, &in_sight).await?;

    let mut since = recent
        .iter()
        .filter(|seen| seen.outside && !(is_routine && seen.repeats_outside))
        .map(Run::outside_since)
        .max();

    if is_routine {
        since = since.max(approvals::chat_outside_since(nano).await?);
    }

    if since.is_some() {
        update!(run {
            outside: true,
            repeats_outside: true,
            outside_at: since,
        })
        .await?;
    }

    Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_conversation_starts_at_the_same_message_for_a_while() {
        let start = |messages| messages - in_sight(messages);

        assert_eq!((start(3), start(100)), (0, 0));
        assert_eq!((start(101), start(120), start(121)), (20, 20, 40));
        assert!((100..500).all(|messages| (81..=100).contains(&in_sight(messages))));
    }
}
