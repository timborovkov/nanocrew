use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};

use laravel::ai::{ContentPart, Message, PendingApproval, Role, ToolCall, ToolOutput, ToolResult};
use laravel::db::{self, values};
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::actions::people::Writer;
use crate::actions::uploads::Sent;
use crate::models::{Nano, Person, Trigger};
use crate::services::approvals::{Declared, is_connected};
use crate::services::mcp::schemas::SEPARATOR;

/// How many messages a chat shows, besides what the nano's routines did.
const MAX_ROWS: u64 = 200;

/// How much it shows of what they did, which is more than the nano itself gets. Only whole runs, and
/// always the newest, so its calls can be answered.
const RUNS_PER_ROUTINE: u64 = 10;
const MAX_ROUTINE_ROWS: u64 = 300;

/// How many routines that aren't shown at all are named one by one.
const MAX_NAMED: usize = 3;

/// One thing shown in a chat.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Entry {
    Said {
        /// Stable across reloads, so the page can keep its place.
        key: String,
        by: Role,
        /// Who wrote it, if that's someone other than whoever is looking.
        writer: Option<String>,
        text: String,
        /// What started this, for messages nobody typed.
        trigger: Trigger,
        /// The routine it belongs to.
        routine: Option<String>,
        /// Someone else wrote it, and the owner passed it on.
        forwarded: bool,
        files: Vec<Sent>,
        at: Timestamp,
    },
    Used(ToolUse),
    /// Runs of a routine that aren't shown.
    Hidden {
        key: String,
        routine: String,
        runs: u64,
    },
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolUse {
    pub key: String,
    pub id: String,
    pub tool: String,
    pub arguments: Value,
    pub output: Option<ToolOutput>,
    pub failed: bool,
    pub denied: bool,
    /// Whether it was for someone else, and what it says is only for them.
    pub private: bool,
}

/// What a nano has done in the current step, before the framework saves it.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Draft {
    /// Only goes up, so a page can tell which of two drafts is newer.
    pub version: u64,
    pub text: String,
    pub tools: Vec<ToolUse>,
    /// Who the nano is working for.
    #[serde(skip)]
    pub person: Option<Person>,
}

#[derive(db::FromRow)]
struct Row {
    id: u64,
    status: String,
    content: String,
    payload: String,
    meta: Option<String>,
    created_at: Timestamp,
}

#[derive(db::FromRow)]
struct Hidden {
    routine: String,
    runs: u64,
    newest: u64,
    /// Whether other runs of the same routine are shown.
    partly: bool,
}

#[derive(Default, Deserialize)]
struct Meta {
    trigger: Option<Trigger>,
    run_id: Option<u64>,
    routine: Option<String>,
    /// Only on messages from before those had a run.
    user_id: Option<u64>,
    forwarded: Option<bool>,
}

struct Saved {
    id: u64,
    message: Message,
    /// What the owner wrote. The model may have been told more, such as where files are.
    said: String,
    trigger: Trigger,
    run_id: Option<u64>,
    routine: Option<String>,
    user_id: Option<u64>,
    forwarded: bool,
    at: Timestamp,
}

impl Saved {
    /// Whose work it belongs to, and their name if it's known.
    fn person<'a>(&self, writers: &'a HashMap<u64, Writer>) -> Option<(u64, Option<&'a str>)> {
        match self.run_id.and_then(|run_id| writers.get(&run_id)) {
            Some(writer) => Some((writer.person_id, Some(&writer.name))),
            None => self.user_id.map(|user_id| (user_id, None)),
        }
    }

    /// The run this message started, unless it only says the server came back.
    fn asked_by(&self) -> Option<u64> {
        self.run_id
            .filter(|_| self.message.role == Role::User && self.trigger != Trigger::Recovery)
    }
}

pub struct Transcript {
    messages: Vec<Saved>,
    awaiting_approval: bool,
}

static DRAFT_VERSION: AtomicU64 = AtomicU64::new(1);

/// Whether everyone who uses a nano may see what one call was given and what came of it, and not only
/// the person it worked for.
pub fn is_public(tool: &str, answered: bool, denied: bool) -> bool {
    !is_connected(tool) && answered && !denied
}

/// What others see a tool called. Which connection it's from is only for whoever has that.
pub fn name_for_others(tool: &str) -> &str {
    tool.split_once(SEPARATOR).map_or(tool, |(_, name)| name)
}

impl ToolUse {
    fn new(key: String, call: ToolCall) -> Self {
        Self {
            key,
            id: call.id,
            tool: call.name,
            arguments: call.arguments,
            output: None,
            failed: false,
            denied: false,
            private: false,
        }
    }

    /// What someone other than its run's person gets to see. What was done on the computer is there for
    /// everyone, but not what was only asked for, and never what went to or came from a connected server.
    fn for_others(self) -> Self {
        if is_public(&self.tool, self.output.is_some(), self.denied) {
            return self;
        }

        Self {
            tool: name_for_others(&self.tool).to_owned(),
            arguments: json!({}),
            output: self.output.map(|_| ToolOutput::text("")),
            private: true,
            ..self
        }
    }

    fn finish(&mut self, result: &ToolResult) {
        self.output = Some(result.output.clone());
        self.failed = result.failed;
        self.denied = result.denied;
    }
}

impl Draft {
    pub fn called(&mut self, call: ToolCall) {
        self.tools.push(ToolUse::new(call.id.clone(), call));
    }

    pub fn returned(&mut self, result: &ToolResult) {
        let position = self.tools.iter().position(|tool| tool.id == result.id);

        let tool = if let Some(position) = position {
            &mut self.tools[position]
        } else {
            // An approved call was made in an earlier step, so this draft hasn't seen it...
            self.called(ToolCall {
                id: result.id.clone(),
                name: result.name.clone(),
                arguments: result.arguments.clone(),
                result_id: result.result_id.clone(),
            });
            let last = self.tools.len() - 1;
            &mut self.tools[last]
        };

        tool.finish(result);
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The part of it that this person may see.
    pub fn seen_by(mut self, person: Person) -> Self {
        if self.person != Some(person) {
            self.tools = self.tools.into_iter().map(ToolUse::for_others).collect();
        }

        self
    }

    /// A copy with a newer version than any before it.
    pub fn advance(&self) -> Self {
        Self {
            version: DRAFT_VERSION.fetch_add(1, Ordering::Relaxed),
            ..self.clone()
        }
    }
}

impl Transcript {
    pub async fn load(nano: &Nano) -> laravel::Result<Self> {
        let (nano_id, conversation_id) = (nano.id, nano.conversation_id.as_str());

        // The join and the `+` let the index find the few runs, instead of reading the whole chat...
        let rows: Vec<Row> = db::query!(
            "WITH RECURSIVE each(routine) AS (
                SELECT MIN(COALESCE(routine_id, routine_name)) FROM runs
                WHERE nano_id = {nano_id} AND trigger = 'routine'
                UNION ALL
                SELECT (
                    SELECT MIN(COALESCE(routine_id, routine_name)) FROM runs
                    WHERE nano_id = {nano_id} AND trigger = 'routine'
                    AND COALESCE(routine_id, routine_name) > each.routine
                ) FROM each WHERE each.routine IS NOT NULL
            )
            SELECT id, status, content, payload, meta, created_at FROM agent_conversation_messages
            WHERE id IN (
                SELECT id FROM (
                    SELECT id FROM agent_conversation_messages
                    WHERE conversation_id = {conversation_id} AND json_extract(meta, '$.routine') IS NULL
                    ORDER BY id DESC LIMIT {MAX_ROWS}
                )
            ) OR id IN (
                SELECT messages.id FROM (
                    SELECT id FROM (
                        SELECT recent.id, ROW_NUMBER() OVER latest AS place, SUM(COUNT(*)) OVER latest AS total
                        FROM (
                            SELECT latest.id FROM each CROSS JOIN runs AS latest ON latest.id IN (
                                SELECT id FROM runs WHERE nano_id = {nano_id} AND trigger = 'routine'
                                AND COALESCE(routine_id, routine_name) = each.routine
                                AND (prompt_saved OR status IN ('running', 'waiting'))
                                ORDER BY id DESC LIMIT {RUNS_PER_ROUTINE}
                            )
                        ) AS recent CROSS JOIN agent_conversation_messages AS messages
                        ON messages.conversation_id = {conversation_id}
                        AND json_extract(messages.meta, '$.run_id') = +recent.id
                        GROUP BY recent.id WINDOW latest AS (ORDER BY MAX(messages.id) DESC)
                    ) WHERE place = 1 OR total <= {MAX_ROUTINE_ROWS}
                ) AS whole CROSS JOIN agent_conversation_messages AS messages
                ON messages.conversation_id = {conversation_id}
                AND json_extract(messages.meta, '$.run_id') = +whole.id
            ) ORDER BY id"
        )
        .select_as()
        .await?;

        let mut messages = Vec::with_capacity(rows.len());
        let mut awaiting_approval = false;

        for row in rows {
            let message: Message = serde_json::from_str(&row.payload)?;

            if message.role == Role::Assistant {
                awaiting_approval = row.status == "awaiting_approval";
            }

            let meta: Meta = row
                .meta
                .as_deref()
                .map(serde_json::from_str)
                .transpose()?
                .unwrap_or_default();

            messages.push(Saved {
                id: row.id,
                message,
                said: row.content,
                run_id: meta.run_id,
                trigger: meta.trigger.unwrap_or(Trigger::Message),
                routine: meta.routine,
                user_id: meta.user_id,
                forwarded: meta.forwarded.unwrap_or(false),
                at: row.created_at,
            });
        }

        Ok(Self {
            messages,
            awaiting_approval,
        })
    }

    /// Leave out what routines did.
    pub fn only_chat(mut self) -> Self {
        self.messages.retain(|saved| saved.routine.is_none());

        self
    }

    /// When the oldest message here was written, if there may be older ones the model can't see.
    pub fn reaches_back_to(&self) -> Option<Timestamp> {
        let mut said = self.messages.iter().filter(|saved| saved.routine.is_none());
        let oldest = said.next()?;

        (said.count() as u64 + 1 >= MAX_ROWS).then_some(oldest.at)
    }

    /// Give the calls in the latest step IDs of their own, if some have none or share one. Returns
    /// whether they needed it.
    ///
    /// Answers and results find their call by its ID, so without this one call's yes could count for
    /// another. Some servers send calls like that.
    pub async fn repair_call_ids(&mut self) -> laravel::Result<bool> {
        let Some(last) = self
            .messages
            .iter()
            .rposition(|saved| saved.message.role == Role::Assistant)
        else {
            return Ok(false);
        };
        let step = self.messages[last].id;
        let (reply, results) = self.messages[last..].split_at_mut(1);
        let mut seen = HashSet::new();

        if reply[0]
            .message
            .tool_calls()
            .all(|call| !call.id.is_empty() && seen.insert(call.id.as_str()))
        {
            return Ok(false);
        }

        let mut results: Vec<_> = results
            .iter_mut()
            .flat_map(|saved| &mut saved.message.content)
            .filter_map(|part| match part {
                ContentPart::ToolResult(result) => Some(result),
                _ => None,
            })
            .collect();

        for (index, part) in reply[0].message.content.iter_mut().enumerate() {
            let ContentPart::ToolCall(call) = part else {
                continue;
            };
            let id = format!("call_{step}_{index}");
            let answer = results.iter().position(|result| {
                result.id == call.id && result.name == call.name && result.arguments == call.arguments
            });

            if let Some(answer) = answer {
                results.swap_remove(answer).id.clone_from(&id);
            }

            call.id = id;
        }

        db::transaction(async |_tx| {
            for saved in &self.messages[last..] {
                db::table("agent_conversation_messages")
                    .filter(db::col("id").eq(saved.id))
                    .update(values! { payload: serde_json::to_string(&saved.message)? })
                    .await?;
            }

            Ok(())
        })
        .await?;

        Ok(true)
    }

    /// Whether exactly this call was turned down with `reason` since the owner last said something.
    pub fn was_refused(&self, tool: &str, arguments: &Value, reason: &str) -> bool {
        self.messages
            .iter()
            .rev()
            .take_while(|saved| saved.message.role != Role::User)
            .flat_map(|saved| &saved.message.content)
            .any(|part| match part {
                ContentPart::ToolResult(result) => {
                    result.denied
                        && result.name == tool
                        && result.arguments == *arguments
                        && result.output == ToolOutput::text(reason)
                }
                _ => false,
            })
    }

    /// The runs whose message is in this part of the conversation.
    pub fn run_ids(&self) -> Vec<u64> {
        self.messages.iter().filter_map(Saved::asked_by).collect()
    }

    /// Every run that left something here.
    pub fn every_run(&self) -> Vec<u64> {
        let runs: HashSet<u64> = self.messages.iter().filter_map(|saved| saved.run_id).collect();

        runs.into_iter().collect()
    }

    /// Whether anyone but this person wrote a message here, or had work done.
    pub fn has_words_of_others(&self, person: Person, writers: &HashMap<u64, Writer>) -> bool {
        self.messages
            .iter()
            .filter_map(|saved| saved.person(writers))
            .any(|(writer, _)| writer != person.id())
    }

    /// Whether anything here was written by someone other than the owner and the nano. A call that was
    /// turned down never ran, so it brought nothing in.
    pub fn brings_outside(&self) -> bool {
        self.messages.iter().any(|saved| {
            saved.trigger.brings_outside()
                || saved.message.content.iter().any(|part| match part {
                    ContentPart::ToolResult(result) => !result.denied && Declared::of(&result.name).brings_outside,
                    ContentPart::Attachment(_) => true,
                    _ => false,
                })
        })
    }

    /// What to show this person, with the files that came with each run's message.
    pub async fn entries(
        &self,
        nano: &Nano,
        viewer: Person,
        writers: &HashMap<u64, Writer>,
        files: &HashMap<u64, Vec<Sent>>,
    ) -> laravel::Result<Vec<Entry>> {
        let routines = self.messages.iter().filter(|saved| saved.routine.is_some());
        // This counts every run there ever was, so only the page asks for it...
        let hidden = not_shown(nano, routines.filter_map(Saved::asked_by).collect()).await?;
        let mut hidden = hidden.iter().peekable();
        let mut entries = Vec::new();
        let mut of_others = HashSet::new();

        for saved in &self.messages {
            while let Some(runs) = hidden.next_if(|runs| saved.asked_by().is_some_and(|run_id| run_id > runs.newest)) {
                entries.push(runs.entry());
            }

            let other = saved
                .person(writers)
                .filter(|(writer, _)| *writer != viewer.id())
                .map(|(_, name)| name.unwrap_or("Someone else").to_owned());

            if saved.message.role == Role::User {
                entries.push(Entry::Said {
                    key: format!("{}-0", saved.id),
                    by: Role::User,
                    writer: other,
                    text: saved.said.clone(),
                    trigger: saved.trigger,
                    routine: saved.routine.clone(),
                    forwarded: saved.forwarded,
                    files: saved
                        .asked_by()
                        .and_then(|run_id| files.get(&run_id).cloned())
                        .unwrap_or_default(),
                    at: saved.at,
                });

                continue;
            }

            for (index, part) in saved.message.content.iter().enumerate() {
                match part {
                    ContentPart::Text { text } if !text.is_empty() => entries.push(Entry::Said {
                        key: format!("{}-{index}", saved.id),
                        by: saved.message.role,
                        writer: None,
                        text: text.clone(),
                        trigger: saved.trigger,
                        routine: saved.routine.clone(),
                        forwarded: false,
                        files: Vec::new(),
                        at: saved.at,
                    }),
                    ContentPart::ToolCall(call) => {
                        if other.is_some() {
                            of_others.insert(entries.len());
                        }

                        // Its own ID may come back in a later message...
                        entries.push(Entry::Used(ToolUse::new(format!("{}-{index}", saved.id), call.clone())));
                    }
                    ContentPart::ToolResult(result) => record_result(&mut entries, result),
                    _ => {}
                }
            }
        }

        entries.extend(hidden.map(Hidden::entry));

        // Only now, because what may be shown depends on how each call ended...
        Ok(entries
            .into_iter()
            .enumerate()
            .map(|(index, entry)| match entry {
                Entry::Used(used) if of_others.contains(&index) => Entry::Used(used.for_others()),
                entry => entry,
            })
            .collect())
    }

    /// The ID of the nano's latest message, which is the one its waiting calls are in.
    pub fn latest_reply(&self) -> Option<u64> {
        let replies = self.messages.iter().rev();

        replies
            .filter(|saved| saved.message.role == Role::Assistant)
            .map(|saved| saved.id)
            .next()
    }

    /// The tool calls waiting for the owner's answer.
    pub fn pending_approvals(&self) -> Vec<PendingApproval> {
        if !self.awaiting_approval {
            return Vec::new();
        }

        self.unanswered_calls()
            .into_iter()
            .map(|call| PendingApproval {
                id: call.id,
                tool: call.name,
                arguments: call.arguments,
                reason: None,
            })
            .collect()
    }

    /// Answer tool calls cut off by a crash or restart, because providers reject a history that
    /// has a call without a result.
    pub async fn settle_interrupted_calls(&mut self, nano: &Nano) -> laravel::Result<()> {
        self.settle(nano, interrupted).await
    }

    /// Answer the calls waiting for the owner, who won't answer them any more.
    pub async fn decline_pending_calls(&mut self, nano: &Nano) -> laravel::Result<()> {
        self.settle(nano, declined).await
    }

    async fn settle(&mut self, nano: &Nano, answer: fn(ToolCall) -> ToolResult) -> laravel::Result<()> {
        // One result would count for every call with the same ID...
        self.repair_call_ids().await?;

        let results: Vec<_> = self.unanswered_calls().into_iter().map(answer).collect();
        let calls = self
            .messages
            .iter()
            .rfind(|saved| saved.message.role == Role::Assistant);

        let Some(calls) = calls.filter(|_| !results.is_empty()) else {
            return Ok(());
        };

        // The answers belong to the same run as the calls...
        let meta = json!({ "trigger": calls.trigger, "run_id": calls.run_id, "routine": calls.routine });

        db::table("agent_conversation_messages")
            .insert(values! {
                conversation_id: nano.conversation_id.as_str(),
                agent: "NanoAgent",
                role: "tool",
                status: "completed",
                content: "",
                payload: serde_json::to_string(&Message::tool_results(results))?,
                meta: meta.to_string(),
                created_at: laravel::now(),
            })
            .await?;

        Ok(())
    }

    fn unanswered_calls(&self) -> Vec<ToolCall> {
        let Some(last) = self
            .messages
            .iter()
            .rposition(|saved| saved.message.role == Role::Assistant)
        else {
            return Vec::new();
        };

        let answered: Vec<_> = self.messages[last + 1..]
            .iter()
            .flat_map(|saved| &saved.message.content)
            .filter_map(|part| match part {
                ContentPart::ToolResult(result) => Some(result.id.as_str()),
                _ => None,
            })
            .collect();

        self.messages[last]
            .message
            .content
            .iter()
            .filter_map(|part| match part {
                ContentPart::ToolCall(call) if !answered.contains(&call.id.as_str()) => Some(call.clone()),
                _ => None,
            })
            .collect()
    }
}

impl Hidden {
    fn entry(&self) -> Entry {
        Entry::Hidden {
            key: format!("hidden-{}", self.newest),
            routine: self.routine.clone(),
            runs: self.runs,
        }
    }
}

/// What the chat leaves out of the routines, if these are the runs it shows.
async fn not_shown(nano: &Nano, shown: Vec<u64>) -> laravel::Result<Vec<Hidden>> {
    if shown.is_empty() {
        return Ok(Vec::new());
    }

    let (nano_id, shown) = (nano.id, serde_json::to_string(&shown)?);

    let hidden: Vec<Hidden> = db::query!(
        "WITH every AS (
            SELECT id, routine_name, COALESCE(routine_id, routine_name) AS routine,
                id IN (SELECT value FROM json_each({shown})) AS shown
            FROM runs WHERE nano_id = {nano_id} AND trigger = 'routine' AND prompt_saved
        )
        SELECT routine_name AS routine, COUNT(*) AS runs, MAX(id) AS newest,
            every.routine IN (SELECT routine FROM every WHERE shown) AS partly
        FROM every WHERE NOT shown GROUP BY every.routine ORDER BY newest"
    )
    .select_as()
    .await?;

    let (mut notes, gone): (Vec<_>, Vec<_>) = hidden.into_iter().partition(|routine| routine.partly);

    // Reminders add up over the years, so many of them share a note...
    if gone.len() > MAX_NAMED {
        notes.push(Hidden {
            routine: format!("{} other routines", gone.len()),
            runs: gone.iter().map(|routine| routine.runs).sum(),
            newest: gone.last().map_or(0, |routine| routine.newest),
            partly: false,
        });
    } else {
        notes.extend(gone);
    }

    notes.sort_by_key(|routine| routine.newest);

    Ok(notes)
}

fn record_result(entries: &mut [Entry], result: &ToolResult) {
    let tool = entries.iter_mut().rev().find_map(|entry| match entry {
        Entry::Used(tool) if tool.id == result.id => Some(tool),
        _ => None,
    });

    if let Some(tool) = tool {
        tool.finish(result);
    }
}

fn declined(call: ToolCall) -> ToolResult {
    ToolResult {
        output: ToolOutput::text("This was never answered, so it never ran."),
        failed: false,
        denied: true,
        ..interrupted(call)
    }
}

/// The chat's `wasStopped` in `resources/js/lib/tools.ts` goes by how this starts.
fn interrupted(call: ToolCall) -> ToolResult {
    ToolResult {
        id: call.id,
        name: call.name,
        arguments: call.arguments,
        output: ToolOutput::text("Interrupted before finishing. It may have partly run."),
        result_id: call.result_id,
        failed: true,
        denied: false,
    }
}
