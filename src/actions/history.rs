use std::fmt::Write;
use std::sync::{Arc, Mutex, PoisonError};

use laravel::ai::{Attachment, AttachmentSource, ContentPart, Message, Role, ToolCall, ToolOutput};
use laravel::db;
use laravel::model::update;
use serde_json::json;

use crate::actions::transcripts::{self, Transcript, interrupted};
use crate::actions::{approvals, coding_sessions, groups, people, questions, unread_tools};
use crate::ai::skills;
use crate::ai::summary::{MANY, Summary};
use crate::models::{ChatId, Nano, Person, Run, RunStatus, Trigger};

/// How many messages a nano gets of its conversation, besides what its routines did.
const MAX_MESSAGES: u64 = 100;

/// How many of them drop out at a time. With one at a time, the conversation would start somewhere else
/// in each run, and no provider could use its cache.
const DROPPED_AT_ONCE: u64 = 20;

/// How much a nano gets of what its routines did: what a run was for, and what came of it.
const RUNS_PER_ROUTINE: u64 = 3;
const MAX_RUNS: u64 = 10;

/// How much it gets of what a run had started when it was cut off.
const MAX_CALLS: usize = 20;
const MAX_ARGUMENTS: usize = 500;

/// What a nano reads instead of a result that isn't for the person it works for now.
const NOT_THEIRS: &str = "This was for someone else who uses you, so what came of it isn't shown here.";

/// The conversation up to a run, for a nano that has routines or quiet runs, or works for more than one person. The
/// runs of routines only take a small part of it, so however many there are, they never push out what
/// was said. What anyone but the run's person wrote is marked as theirs, and what only they may see is
/// left out.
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

/// Leave out every result whose call isn't there, answer every call without a result, and empty a call
/// that can't be read. Providers reject all of them. Only for a history in which nothing is still going.
pub fn complete(messages: impl IntoIterator<Item = Message>) -> Vec<Message> {
    let mut open: Vec<ToolCall> = Vec::new();
    let mut kept = Vec::new();

    for mut message in messages {
        if message.role != Role::Tool {
            kept.extend(cut_off(&mut open));
        }

        for part in &mut message.content {
            if let ContentPart::ToolCall(call) = part {
                transcripts::only_fields(&mut call.arguments);
            }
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
    /// What it came from, for a message.
    trigger: Option<Trigger>,
    /// Who wrote it, for a message.
    writer_id: Option<u64>,
    writer: Option<String>,
}

impl Row {
    fn is_theirs(&self, person: Person) -> bool {
        self.writer_id == Some(person.id())
    }

    fn message(&self, person: Person) -> laravel::Result<Message> {
        let mut message: Message = serde_json::from_str(&self.payload)?;

        let Some(writer_id) = self.writer_id.filter(|id| *id != person.id()) else {
            return Ok(message);
        };
        let name = self.writer.as_deref().unwrap_or("someone else");

        if message.role == Role::User {
            for part in &mut message.content {
                if let ContentPart::Text { text } = part {
                    *text = match self.trigger {
                        Some(Trigger::Group | Trigger::Mention) => {
                            groups::told_before(name, writer_id, &self.content, text)
                        }
                        // What was said there is only for its person, so others get what the page shows them...
                        Some(trigger) if trigger.is_private() => people::quoted(name, writer_id, &self.content),
                        _ => people::quoted(
                            name,
                            writer_id,
                            &questions::without(&coding_sessions::without(&skills::without(&self.content, text))),
                        ),
                    };
                }
            }
        }

        Ok(message)
    }
}

/// Take out what a nano did for others that only they may see, as `ToolUse::for_others` does on the page.
/// The calls and their results stay in place, or providers reject the conversation. The model may be
/// another person's, so not even their provider gets to see it.
fn hide_what_is_private(past: &mut [(bool, Message)]) {
    let mut from = 0;

    while from < past.len() {
        let to = past[from + 1..]
            .iter()
            .position(|(_, message)| message.role == Role::Assistant)
            .map_or(past.len(), |next| from + 1 + next);
        let (reply, after) = past[from..to].split_at_mut(1);
        let (is_theirs, reply) = &mut reply[0];
        from = to;

        if *is_theirs || reply.role != Role::Assistant {
            continue;
        }

        let mut results: Vec<_> = after
            .iter_mut()
            .flat_map(|(_, message)| &mut message.content)
            .filter_map(|part| match part {
                ContentPart::ToolResult(result) => Some(result),
                _ => None,
            })
            .collect();

        // What it thought may say what it read, also in the provider's own form...
        reply.replay_blocks.clear();
        reply.replay_provider = None;
        reply
            .content
            .retain(|part| matches!(part, ContentPart::Text { .. } | ContentPart::ToolCall(_)));

        for part in &mut reply.content {
            let ContentPart::ToolCall(call) = part else {
                continue;
            };
            let mut answers: Vec<_> = results.iter_mut().filter(|result| result.id == call.id).collect();
            let denied = answers.iter().any(|result| result.denied);

            if transcripts::is_public(&call.name, !answers.is_empty(), denied) {
                transcripts::keep_providers_private(&call.name, &mut call.arguments, None);

                for result in &mut answers {
                    let result = &mut **result;
                    transcripts::keep_private(&call.name, result.failed, &mut result.output);
                    transcripts::keep_providers_private(&call.name, &mut result.arguments, Some(&mut result.output));
                }

                continue;
            }

            call.name = transcripts::name_for_others(&call.name).to_owned();
            call.arguments = json!({});

            for result in &mut answers {
                result.name.clone_from(&call.name);
                result.arguments = json!({});
                result.output = ToolOutput::text(NOT_THEIRS);
            }
        }
    }
}

/// How many of a conversation's messages to load.
fn in_sight(messages: u64) -> u64 {
    let too_many = messages.saturating_sub(MAX_MESSAGES);

    messages - too_many.next_multiple_of(DROPPED_AT_ONCE)
}

/// How many messages the framework should load by itself.
pub async fn latest(nano: &Nano, run: &Run) -> laravel::Result<usize> {
    let messages = db::table("agent_conversation_messages")
        .filter(db::col("conversation_id").eq(nano.conversation_id.as_str()))
        .count()
        .await?;

    // A long run still needs everything it did itself...
    let own = match first_of(nano, run).await? {
        Some(first) => count_from(nano, first).await?,
        None => 0,
    };

    Ok(usize::try_from(in_sight(messages).max(own))?)
}

/// The run's first message.
async fn first_of(nano: &Nano, run: &Run) -> laravel::Result<Option<u64>> {
    let (conversation_id, run_id) = (nano.conversation_id.as_str(), run.id);

    db::query!(
        "SELECT MIN(id) FROM agent_conversation_messages
        WHERE conversation_id = {conversation_id} AND json_extract(meta, '$.run_id') = {run_id}"
    )
    .scalar::<Option<u64>>()
    .await
    .map(Option::flatten)
}

async fn count_from(nano: &Nano, start: u64) -> laravel::Result<u64> {
    db::table("agent_conversation_messages")
        .filter(db::col("conversation_id").eq(nano.conversation_id.as_str()))
        .filter(db::col("id").ge(start))
        .count()
        .await
}

/// The newest summary of this conversation that is for the run's person, and the last message it
/// stands for. One of an earlier run only counts while the nano could still see some of what that run
/// did after it, so it never brings back what has long been out of sight, or words from outside that
/// nobody would remember.
async fn summary_for(nano: &Nano, run: &Run) -> laravel::Result<Option<(Summary, u64)>> {
    let latest = Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .filter(Run::user_id.eq(run.user_id))
        .filter(match run.conversation() {
            ChatId::Nano(_) => Run::group_id.is_null() & Run::subagent_id.is_null(),
            ChatId::Group(id) => Run::group_id.eq(id) & Run::subagent_id.is_null(),
            ChatId::Subagent(id) => Run::subagent_id.eq(id),
        })
        .filter(!Run::summary_until.is_null())
        // What a routine did only takes a small part of the chat...
        .filter(Run::trigger.ne(Trigger::Routine) | Run::id.eq(run.id))
        .order_by(Run::summary_until.desc())
        .first()
        .await?;
    let Some((from, summary, until)) = latest.and_then(|from| Some((from.id, from.summary?.0, from.summary_until?)))
    else {
        return Ok(None);
    };

    let conversation_id = nano.conversation_id.as_str();
    let is_in_sight = from == run.id
        || db::query!(
            "SELECT id FROM (
                SELECT id, meta FROM agent_conversation_messages
                WHERE conversation_id = {conversation_id} AND json_extract(meta, '$.routine') IS NULL
                ORDER BY id DESC LIMIT {MAX_MESSAGES}
            ) WHERE id > {until} AND json_extract(meta, '$.run_id') = {from} LIMIT 1"
        )
        .scalar::<u64>()
        .await?
        .is_some();

    Ok(is_in_sight.then_some((summary, until)))
}

/// What came before a run. Empty if the nano has no routine or quiet runs, works for one person only and has no
/// summary, because then the framework loads the right messages by itself.
pub async fn before(nano: &Nano, run: &Run) -> laravel::Result<Option<Earlier>> {
    let any = Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .filter(Run::trigger.eq(Trigger::Routine) | Run::quiet.eq(true) | Run::user_id.ne(run.user_id))
        .exists()
        .await?;

    let (conversation_id, user_id) = (nano.conversation_id.as_str(), run.user_id);
    let (summary, after) = match summary_for(nano, run).await? {
        Some((summary, until)) => (Some(summary), until),
        None => (None, 0),
    };

    // The first messages don't have a run, and they may be from someone who left...
    if !any
        && summary.is_none()
        && db::query!(
            "SELECT id FROM agent_conversation_messages
            WHERE conversation_id = {conversation_id} AND json_extract(meta, '$.run_id') IS NULL
                AND json_extract(meta, '$.user_id') IS NOT {user_id} LIMIT 1"
        )
        .scalar::<u64>()
        .await?
        .is_none()
    {
        return Ok(None);
    }

    let start = start_of(nano, run, after).await?;

    let own = match start {
        Some(start) => count_from(nano, start).await?,
        None => 0,
    };
    // The framework always loads one, even if none of them are the run's own...
    let twice = if own == 0 { last_is_loaded(nano).await? } else { 0 };
    let end = start.unwrap_or(i64::MAX as u64);

    let room = in_sight(count_said(nano, after, end).await? + own).saturating_sub(own);
    let mut rows = said(nano, after, end, room).await?;
    rows.extend(what_routines_did(nano, end, run.into()).await?);

    if run.trigger == Trigger::Routine && start.is_some() {
        rows.extend(own_before(nano, run, end).await?);
    }

    // The summary has what came before...
    rows.retain(|row| row.id > after);

    rows.sort_by_key(|row| row.id);

    let mut past = Vec::with_capacity(rows.len());

    for row in rows {
        past.push(match row.role.as_str() {
            "summary" => (true, Message::assistant(row.content)),
            _ => (row.is_theirs(run.into()), with_images(row.message(run.into())?).await),
        });
    }

    hide_what_is_private(&mut past);

    let past = past.into_iter().map(|(_, message)| message);
    let messages = summary
        .iter()
        .flat_map(Summary::messages)
        .chain(past)
        .filter(|message| !message.content.is_empty())
        .collect();

    Ok(Some(Earlier {
        messages,
        own: usize::try_from(own)?,
        twice,
    }))
}

/// Where a run's own messages begin, if it has any. The framework loads everything from there on.
///
/// A run that waited for its owner may have had a lot happen in between. Whatever routines did then
/// should stay as short as ever, and what was said shouldn't be more than usual. A routine never waits
/// for long.
///
/// The framework loads it as it's saved, so nothing of someone else's may be in there, neither what they
/// wrote nor what only they may see.
async fn start_of(nano: &Nano, run: &Run, after: u64) -> laravel::Result<Option<u64>> {
    let conversation_id = nano.conversation_id.as_str();
    let Some(first) = first_of(nano, run).await? else {
        return Ok(None);
    };
    let user_id = run.user_id;
    let of_others = db::query!(
        "SELECT MAX(messages.id) FROM agent_conversation_messages AS messages
        LEFT JOIN runs ON runs.id = json_extract(messages.meta, '$.run_id')
        WHERE messages.conversation_id = {conversation_id} AND messages.id > {first}
            AND COALESCE(runs.user_id, json_extract(messages.meta, '$.user_id')) IS NOT {user_id}"
    )
    .scalar::<Option<u64>>()
    .await?
    .flatten();
    let first = of_others.map_or(first, |id| id + 1).max(after + 1);

    if run.trigger == Trigger::Routine || run.waiting_since.is_none() {
        return db::query!(
            "SELECT MIN(id) FROM agent_conversation_messages
            WHERE conversation_id = {conversation_id} AND id >= {first}"
        )
        .scalar::<Option<u64>>()
        .await
        .map(Option::flatten);
    }

    db::query!(
        "SELECT MIN(id) FROM (
            SELECT id FROM agent_conversation_messages
            WHERE conversation_id = {conversation_id} AND id >= {first} AND id > COALESCE((
                SELECT MAX(id) FROM agent_conversation_messages
                WHERE conversation_id = {conversation_id} AND json_extract(meta, '$.routine') IS NOT NULL
            ), 0)
            ORDER BY id DESC LIMIT {MANY}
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

/// What a routine's run said and did before the part that the framework loads.
async fn own_before(nano: &Nano, run: &Run, end: u64) -> laravel::Result<Vec<Row>> {
    let (conversation_id, run_id) = (nano.conversation_id.as_str(), run.id);

    db::query!(
        "SELECT messages.id, messages.role, messages.content, messages.payload,
            json_extract(messages.meta, '$.trigger') AS trigger,
            users.id AS writer_id, users.name AS writer
        FROM agent_conversation_messages AS messages
        LEFT JOIN runs ON runs.id = {run_id}
        LEFT JOIN users ON users.id = runs.user_id
        WHERE messages.conversation_id = {conversation_id}
            AND json_extract(messages.meta, '$.run_id') = {run_id} AND messages.id < {end}"
    )
    .select_as()
    .await
}

/// A long chat has tens of thousands, so the index `agent_messages_said` has what this asks for.
async fn count_said(nano: &Nano, after: u64, end: u64) -> laravel::Result<u64> {
    let conversation_id = nano.conversation_id.as_str();
    let count = db::query!(
        "SELECT COUNT(*) FROM agent_conversation_messages
        WHERE conversation_id = {conversation_id} AND id > {after} AND id < {end}
            AND json_extract(meta, '$.routine') IS NULL AND json_extract(meta, '$.quiet') IS NULL"
    )
    .scalar::<u64>()
    .await?;

    Ok(count.unwrap_or_default())
}

/// The last messages that don't belong to a routine or a quiet run, oldest first.
async fn said(nano: &Nano, after: u64, end: u64, limit: u64) -> laravel::Result<Vec<Row>> {
    let conversation_id = nano.conversation_id.as_str();

    db::query!(
        "SELECT messages.id, messages.role, messages.content, messages.payload,
            json_extract(messages.meta, '$.trigger') AS trigger,
            users.id AS writer_id, users.name AS writer
        FROM (
            SELECT id, role, content, payload, meta FROM agent_conversation_messages
            WHERE conversation_id = {conversation_id} AND id > {after} AND id < {end}
                AND json_extract(meta, '$.routine') IS NULL AND json_extract(meta, '$.quiet') IS NULL
            ORDER BY id DESC LIMIT {limit}
        ) AS messages
        LEFT JOIN runs ON runs.id = json_extract(messages.meta, '$.run_id')
        LEFT JOIN users ON users.id = COALESCE(runs.user_id, json_extract(messages.meta, '$.user_id'))"
    )
    .select_as()
    .await
}

/// The runs of routines that a nano gets to see, newest first, without those that had nothing to report.
/// In a group, it sees none. Once a routine is gone, only its name is left to tell them apart.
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
                AND (status = 'completed' OR status IN ('failed', 'stopped') AND prompt_saved) AND quiet = 0
                ORDER BY id DESC LIMIT {RUNS_PER_ROUTINE}
            ) ORDER BY latest.id DESC LIMIT {MAX_RUNS}
        ) ORDER BY id DESC"
    )
    .select_as()
    .await
}

/// The instruction of each recent run and what came of it: its last words, or if it never got that
/// far, what it had started.
async fn what_routines_did(nano: &Nano, end: u64, person: Person) -> laravel::Result<Vec<Row>> {
    let conversation_id = nano.conversation_id.as_str();
    let mut told = Vec::new();

    for run in recent_runs(nano).await? {
        let run_id = run.id;
        let mut rows: Vec<Row> = db::query!(
            "SELECT messages.id, messages.role, messages.content, messages.payload,
            json_extract(messages.meta, '$.trigger') AS trigger,
                users.id AS writer_id, users.name AS writer
            FROM agent_conversation_messages AS messages
            LEFT JOIN runs ON runs.id = {run_id}
            LEFT JOIN users ON users.id = runs.user_id
            WHERE messages.conversation_id = {conversation_id}
                AND json_extract(messages.meta, '$.run_id') = {run_id} AND messages.id < {end}
            ORDER BY messages.id"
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
            .filter(|row| run.status == RunStatus::Completed && !groups::is_pass(&row.content));
        let (id, content) = match reply {
            Some(reply) => (reply.id, reply.content.clone()),
            None => (last, cut_short(&run, &rows, person)?),
        };

        told.push(rows.swap_remove(asked));
        told.push(Row {
            id,
            role: "summary".to_owned(),
            content,
            payload: String::new(),
            trigger: None,
            writer_id: None,
            writer: None,
        });
    }

    Ok(told)
}

/// What a run without an answer leaves behind. The nano has to know, or it says it never did
/// something, or does it twice. For someone else, only what they may know of it.
fn cut_short(run: &Run, rows: &[Row], person: Person) -> laravel::Result<String> {
    let is_theirs = Person::from(run) == person;
    let mut calls: Vec<(ToolCall, &str, bool)> = Vec::new();

    for row in rows {
        let message: Message = serde_json::from_str(&row.payload)?;

        for part in message.content {
            match part {
                ContentPart::ToolCall(call) => {
                    calls.push((call, "no result, so it may have partly run", is_theirs));
                }
                ContentPart::ToolResult(result) => {
                    if let Some(call) = calls.iter_mut().rfind(|(call, ..)| call.id == result.id) {
                        call.1 = match (result.denied, result.failed) {
                            (true, _) => "turned down, so it never ran",
                            (_, true) => "failed or was cut off, so it may have partly run",
                            _ => "finished",
                        };
                        call.2 = is_theirs || transcripts::is_public(&call.0.name, true, result.denied);

                        if !is_theirs {
                            transcripts::keep_providers_private(&call.0.name, &mut call.0.arguments, None);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    let ended = match (run.status, &run.error) {
        (RunStatus::Stopped, _) => "was stopped before I was done.".to_owned(),
        (RunStatus::Failed, Some(error)) if is_theirs => format!("failed before I was done. {error}"),
        (RunStatus::Failed, _) => "failed before I was done.".to_owned(),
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

    for (call, went, is_shown) in &calls[left_out..] {
        if !is_shown {
            write!(told, "\n- {}: {went}", transcripts::name_for_others(&call.name))?;
            continue;
        }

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
        let transcript = Transcript::load(nano).await?;
        since = since
            .max(approvals::chat_outside_since(nano).await?)
            .max(people::others_since(nano, (&*run).into(), &transcript).await?);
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
    use laravel::ai::ToolResult;

    use super::*;

    #[test]
    fn a_conversation_starts_at_the_same_message_for_a_while() {
        let start = |messages| messages - in_sight(messages);

        assert_eq!((start(3), start(100)), (0, 0));
        assert_eq!((start(101), start(120), start(121)), (20, 20, 40));
        assert!((100..500).all(|messages| (81..=100).contains(&in_sight(messages))));
    }

    #[test]
    fn a_call_that_cannot_be_read_has_no_fields() {
        let call = |id: &str, arguments| {
            ContentPart::ToolCall(ToolCall {
                id: id.to_owned(),
                name: "make_artifact".to_owned(),
                arguments,
                result_id: None,
            })
        };
        let mut message = Message::assistant("On it.");
        message.content.push(call("broken", json!("{\"title\": \"Te")));
        message.content.push(call("fine", json!({ "title": "Tea" })));

        let kept = complete([message]);
        let sent: Vec<_> = kept[0].tool_calls().map(|call| call.arguments.clone()).collect();

        assert_eq!(sent, [json!({}), json!({ "title": "Tea" })]);
        assert_eq!(kept.len(), 2);
    }

    #[test]
    fn what_went_wrong_for_someone_stays_out_of_what_others_models_get() {
        let call = ToolCall {
            id: "a".to_owned(),
            name: "look_at_page".to_owned(),
            arguments: json!({ "id": 1 }),
            result_id: None,
        };
        let mut reply = Message::assistant("Fixed.");
        reply.content.push(ContentPart::ToolCall(call.clone()));
        let looked = json!({ "id": 1, "problems": [
            { "found_by": "check", "says": "never closed" },
            { "found_by": "browser", "says": "No user ada" },
        ] });
        let result = Message::tool_results(vec![ToolResult {
            id: call.id.clone(),
            name: call.name.clone(),
            arguments: call.arguments.clone(),
            output: ToolOutput::Json(looked),
            result_id: None,
            failed: false,
            denied: false,
        }]);
        let past = |is_theirs| vec![(is_theirs, reply.clone()), (is_theirs, result.clone())];

        for (is_theirs, tells) in [(true, true), (false, false)] {
            let mut past = past(is_theirs);
            hide_what_is_private(&mut past);
            let sent = serde_json::to_string(&past).expect("JSON");
            assert_eq!(sent.contains("No user ada"), tells, "{sent}");
            assert!(sent.contains("never closed"), "{sent}");
        }
    }
}
