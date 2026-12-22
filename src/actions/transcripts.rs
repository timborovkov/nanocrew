use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};

use laravel::ai::{ContentPart, Message, PendingApproval, Role, ToolCall, ToolOutput, ToolResult};
use laravel::db::{self, values};
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::actions::replies::{self, Quote};
use crate::actions::uploads::Sent;
use crate::models::{Nano, Trigger};
use crate::services::approvals::Declared;

const MAX_ROWS: u64 = 200;

/// How many messages to show on each side of an earlier one.
const AROUND: u64 = 20;

/// The status of results that only say a call still waits for the owner.
pub const SET_ASIDE: &str = "set_aside";

/// One thing shown in a chat.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Entry {
    Said {
        /// Stable across reloads, so the page can keep its place.
        key: String,
        by: Role,
        text: String,
        /// What started this, for messages nobody typed.
        trigger: Trigger,
        files: Vec<Sent>,
        /// The message this one answers.
        reply_to: Option<Quote>,
        at: Timestamp,
    },
    Used(ToolUse),
}

#[derive(Debug, Clone, Serialize)]
pub struct ToolUse {
    pub key: String,
    /// The run it belongs to, so a page can fold everything one did.
    pub run_id: Option<u64>,
    pub id: String,
    pub tool: String,
    pub arguments: Value,
    pub output: Option<ToolOutput>,
    pub failed: bool,
    pub denied: bool,
}

/// What a nano has done in the current step, before the framework saves it.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Draft {
    /// Only goes up, so a page can tell which of two drafts is newer.
    pub version: u64,
    pub run_id: Option<u64>,
    pub text: String,
    pub tools: Vec<ToolUse>,
}

#[derive(db::FromRow)]
struct Row {
    id: u64,
    role: String,
    status: String,
    content: String,
    payload: String,
    meta: Option<String>,
    created_at: Timestamp,
}

#[derive(Default, Deserialize)]
struct Meta {
    trigger: Option<Trigger>,
    run_id: Option<u64>,
}

struct Saved {
    id: u64,
    message: Message,
    /// What the owner wrote. The model may have been told more, such as where files are.
    said: String,
    trigger: Trigger,
    run_id: Option<u64>,
    /// Its results only say that the calls still wait.
    set_aside: bool,
    at: Timestamp,
}

impl Saved {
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

impl ToolUse {
    fn new(key: String, run_id: Option<u64>, call: ToolCall) -> Self {
        Self {
            key,
            run_id,
            id: call.id,
            tool: call.name,
            arguments: call.arguments,
            output: None,
            failed: false,
            denied: false,
        }
    }

    fn finish(&mut self, result: &ToolResult) {
        self.output = Some(result.output.clone());
        self.failed = result.failed;
        self.denied = result.denied;
    }
}

impl Draft {
    pub fn of(run_id: u64) -> Self {
        Self {
            run_id: Some(run_id),
            ..Self::default()
        }
    }

    pub fn called(&mut self, call: ToolCall) {
        self.tools.push(ToolUse::new(call.id.clone(), self.run_id, call));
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
        *self = Self {
            run_id: self.run_id,
            ..Self::default()
        };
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
        Self::of(newest(rows_of(nano), MAX_ROWS).await?)
    }

    /// The conversation as it was right after this message.
    pub async fn until(nano: &Nano, message_id: u64) -> laravel::Result<Self> {
        Self::of(newest(rows_of(nano).filter(db::col("id").le(message_id)), MAX_ROWS).await?)
    }

    /// A few messages around an earlier one, all from before `self`. The second value says whether
    /// some between the two are missing.
    pub async fn around(&self, nano: &Nano, message_id: u64) -> laravel::Result<Option<(Self, bool)>> {
        let Some(start) = self
            .messages
            .first()
            .map(|saved| saved.id)
            .filter(|start| message_id < *start)
        else {
            return Ok(None);
        };

        let mut rows = newest(rows_of(nano).filter(db::col("id").le(message_id)), AROUND).await?;
        let mut after = rows_of(nano)
            .filter(db::col("id").gt(message_id))
            .filter(db::col("id").lt(start))
            .order_by(db::col("id").asc())
            .limit(MAX_ROWS)
            .get::<Row>()
            .await?;
        let all = after.len();

        // A step's results come after it, and without them it would look unfinished...
        let end = after
            .iter()
            .enumerate()
            .position(|(index, row)| index >= AROUND as usize && row.role != "tool")
            .unwrap_or(all);
        after.truncate(end);
        rows.extend(after);

        Ok(Some((Self::of(rows)?, end < all)))
    }

    fn of(rows: Vec<Row>) -> laravel::Result<Self> {
        let mut messages = Vec::with_capacity(rows.len());
        let mut awaiting_approval = false;
        let mut latest_run = None;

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

            // Work that went on after an answer didn't always say whose it was...
            latest_run = meta.run_id.or(latest_run);

            messages.push(Saved {
                id: row.id,
                said: row.content,
                run_id: if message.role == Role::User {
                    meta.run_id
                } else {
                    latest_run
                },
                set_aside: row.status == SET_ASIDE,
                trigger: meta.trigger.unwrap_or(Trigger::Message),
                at: row.created_at,
                message,
            });
        }

        Ok(Self {
            messages,
            awaiting_approval,
        })
    }

    /// When the oldest message here was written, if there may be older ones the model can't see.
    pub fn reaches_back_to(&self) -> Option<Timestamp> {
        let full = self.messages.len() as u64 >= MAX_ROWS;

        self.messages.first().filter(|_| full).map(|saved| saved.at)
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

    /// Every run that wrote something here, or whose message is here.
    pub fn all_run_ids(&self) -> Vec<u64> {
        let ids: BTreeSet<_> = self.messages.iter().filter_map(|saved| saved.run_id).collect();

        ids.into_iter().collect()
    }

    /// What to show, with the files that came with each run's message, and the message it answers.
    pub fn entries(&self, files: &HashMap<u64, Vec<Sent>>, quotes: &HashMap<u64, Quote>) -> Vec<Entry> {
        let mut entries = Vec::new();

        for saved in self.messages.iter().filter(|saved| !saved.set_aside) {
            if saved.message.role == Role::User {
                let run_id = saved.asked_by();

                entries.push(Entry::Said {
                    key: run_id.map_or_else(|| replies::key_of_part(saved.id, 0), replies::key_of_run),
                    by: Role::User,
                    text: saved.said.clone(),
                    trigger: saved.trigger,
                    files: run_id.and_then(|id| files.get(&id).cloned()).unwrap_or_default(),
                    reply_to: run_id.and_then(|id| quotes.get(&id).cloned()),
                    at: saved.at,
                });

                continue;
            }

            for (index, part) in saved.message.content.iter().enumerate() {
                let key = replies::key_of_part(saved.id, index);

                match part {
                    ContentPart::Text { text } if !text.is_empty() => entries.push(Entry::Said {
                        key,
                        by: saved.message.role,
                        text: text.clone(),
                        trigger: saved.trigger,
                        files: Vec::new(),
                        reply_to: None,
                        at: saved.at,
                    }),
                    ContentPart::ToolCall(call) => {
                        // Its own ID may come back in a later message...
                        entries.push(Entry::Used(ToolUse::new(key, saved.run_id, call.clone())));
                    }
                    ContentPart::ToolResult(result) => record_result(&mut entries, result),
                    _ => {}
                }
            }
        }

        entries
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

        if results.is_empty() {
            return Ok(());
        }

        db::table("agent_conversation_messages")
            .insert(values! {
                conversation_id: nano.conversation_id.as_str(),
                agent: "NanoAgent",
                role: "tool",
                status: "completed",
                content: "",
                payload: serde_json::to_string(&Message::tool_results(results))?,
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

fn rows_of(nano: &Nano) -> db::Builder {
    db::table("agent_conversation_messages")
        .select(["id", "role", "status", "content", "payload", "meta", "created_at"])
        .filter(db::col("conversation_id").eq(nano.conversation_id.as_str()))
}

/// The last of these, oldest first.
async fn newest(rows: db::Builder, limit: u64) -> laravel::Result<Vec<Row>> {
    let mut rows = rows.order_by(db::col("id").desc()).limit(limit).get::<Row>().await?;
    rows.reverse();

    Ok(rows)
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

pub fn declined(call: ToolCall) -> ToolResult {
    ToolResult {
        output: ToolOutput::text("This was never answered, so it never ran."),
        failed: false,
        denied: true,
        ..interrupted(call)
    }
}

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
