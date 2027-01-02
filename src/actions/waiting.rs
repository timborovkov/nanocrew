//! Steps that wait for their owner while the nano goes on with something else.
//!
//! Providers only take a history in which every call has a result, and the framework only answers the
//! calls of the latest step. So when other work starts, a waiting step is set aside with results that
//! say it's still open. Once its owner answers, it moves to the end of the conversation and runs there.

use laravel::ai::{ContentPart, Message, PendingApproval, Role, ToolCall, ToolOutput, ToolResult};
use laravel::db::{self, values};
use serde_json::Value;

use crate::actions::approvals;
use crate::actions::transcripts::{SET_ASIDE, Transcript, declined};
use crate::actions::{groups, unread_tools};
use crate::models::{Nano, Person, Run, RunStatus};
use crate::services::approvals::Declared;

const MESSAGES: &str = "agent_conversation_messages";

const STILL_OPEN: &str = "Your owner hasn't answered this yet, so it hasn't run. They still can, and it runs if they \
    say yes. Don't ask for it again, and don't try to get the same result another way.";

const LEAVE_THE_PAGE: &str = "They need the page that's open in your browser, so you can't open another one, click or \
    type until they answer. Don't change it with a command either.";

/// More than one step can have after it.
const MAX_RESULT_ROWS: u64 = 10;

#[derive(db::FromRow)]
struct Row {
    id: u64,
    agent: String,
    role: String,
    status: String,
    content: String,
    payload: String,
    usage: Option<String>,
    meta: Option<String>,
}

/// The step a run waits on, with the results its calls already have.
pub struct Step {
    row: Row,
    message: Message,
    results: Vec<(Row, Message)>,
}

impl Step {
    pub async fn load(nano: &Nano, message_id: u64) -> laravel::Result<Option<Self>> {
        let mut rows = db::table(MESSAGES)
            .select(["id", "agent", "role", "status", "content", "payload", "usage", "meta"])
            .filter(db::col("conversation_id").eq(nano.conversation_id.as_str()))
            .filter(db::col("id").ge(message_id))
            .order_by(db::col("id").asc())
            .limit(MAX_RESULT_ROWS)
            .get::<Row>()
            .await?
            .into_iter();

        let Some(row) = rows.next().filter(|row| row.id == message_id) else {
            return Ok(None);
        };
        let message = serde_json::from_str(&row.payload)?;
        let mut results = Vec::new();

        for row in rows.take_while(|row| row.role == "tool") {
            let message = serde_json::from_str(&row.payload)?;
            results.push((row, message));
        }

        Ok(Some(Self { row, message, results }))
    }

    /// The calls its owner can still answer.
    pub fn pending(&self) -> Vec<PendingApproval> {
        self.open_calls()
            .map(|call| PendingApproval {
                id: call.id.clone(),
                tool: call.name.clone(),
                arguments: call.arguments.clone(),
                reason: None,
            })
            .collect()
    }

    /// What the nano said along with the calls.
    pub fn said(&self) -> String {
        self.message.text()
    }

    fn open_calls(&self) -> impl Iterator<Item = &ToolCall> {
        self.message.tool_calls().filter(|call| {
            !self
                .results
                .iter()
                .filter(|(row, _)| row.status != SET_ASIDE)
                .flat_map(|(_, message)| &message.content)
                .any(|part| matches!(part, ContentPart::ToolResult(result) if result.id == call.id))
        })
    }

    fn set_aside(&self) -> Option<&Row> {
        self.results
            .iter()
            .map(|(row, _)| row)
            .find(|row| row.status == SET_ASIDE)
    }

    async fn delete(&self, row: &Row) -> laravel::Result<()> {
        db::table(MESSAGES).filter(db::col("id").eq(row.id)).delete().await?;

        Ok(())
    }

    /// Write the calls down again as the latest step. What the nano said with them stays where it is.
    async fn move_to_the_end(self, nano: &Nano) -> laravel::Result<()> {
        let is_text = |part: &ContentPart| matches!(part, ContentPart::Text { text } if !text.is_empty());
        let (said, asked): (Vec<_>, Vec<_>) = self.message.content.iter().cloned().partition(is_text);

        if said.is_empty() {
            self.delete(&self.row).await?;
        } else {
            // What a provider wants to see again belongs with the calls...
            let said = Message {
                role: Role::Assistant,
                content: said,
                replay_blocks: Vec::new(),
                replay_provider: None,
            };

            db::table(MESSAGES)
                .filter(db::col("id").eq(self.row.id))
                .update(values! {
                    payload: serde_json::to_string(&said)?,
                    status: "completed",
                })
                .await?;
        }

        let mut asked = Message {
            content: asked,
            ..self.message.clone()
        };
        // ...but Gemini's and Claude's have the words in them too, and those stay where they are.
        asked
            .replay_blocks
            .retain(|block| !matches!(block.data["type"].as_str(), Some("model_output" | "text")));

        insert(
            nano,
            &self.row,
            "awaiting_approval",
            "",
            &serde_json::to_string(&asked)?,
        )
        .await?;

        for (row, _) in &self.results {
            self.delete(row).await?;

            if row.status != SET_ASIDE {
                insert(nano, row, &row.status, &row.content, &row.payload).await?;
            }
        }

        Ok(())
    }
}

/// Open calls of the latest step again, because their servers want to know something first. They have a result
/// that says so, and that goes. The step gets a new ID, so nothing meant for an earlier card can answer this one.
pub async fn reopen(nano: &Nano, calls: &[String]) -> laravel::Result<()> {
    let Some(message_id) = Transcript::load(nano).await?.latest_reply() else {
        return Ok(());
    };
    let Some(mut step) = Step::load(nano, message_id).await? else {
        return Ok(());
    };
    let is_open = |id: &str| calls.iter().any(|call| call == id);

    for (row, message) in &mut step.results {
        message
            .content
            .retain(|part| !matches!(part, ContentPart::ToolResult(result) if is_open(&result.id)));
        row.payload = serde_json::to_string(message)?;
    }

    let (kept, empty) = step
        .results
        .into_iter()
        .partition(|(_, message): &(Row, Message)| !message.content.is_empty());
    step.results = kept;

    // Those calls did begin, but nothing came of it...
    let mut meta: Value = step.row.meta.as_deref().map_or(Ok(Value::Null), serde_json::from_str)?;

    if let Some(meta) = meta.as_object_mut() {
        meta.remove("started");
        step.row.meta = Some(serde_json::to_string(meta)?);
    }

    db::transaction(async |_tx| {
        for (row, _) in &empty {
            step.delete(row).await?;
        }

        step.move_to_the_end(nano).await
    })
    .await
}

async fn insert(nano: &Nano, like: &Row, status: &str, content: &str, payload: &str) -> laravel::Result<()> {
    db::table(MESSAGES)
        .insert(values! {
            conversation_id: nano.conversation_id.as_str(),
            agent: like.agent.as_str(),
            role: like.role.as_str(),
            status: status,
            content: content,
            payload: payload,
            usage: like.usage.as_deref(),
            meta: like.meta.as_deref(),
            created_at: laravel::now(),
        })
        .await?;

    Ok(())
}

/// The runs with a step their owner hasn't answered, or whose answer hasn't been acted on, in any of
/// the nano's chats, oldest first. Every step asks for them. With the order in SQL, it would read all that the nano
/// ever did in that order, instead of looking up the few that wait.
async fn open(nano: &Nano) -> laravel::Result<Vec<Run>> {
    let mut runs = Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .filter(Run::waits_in.is_not_null())
        .filter(Run::status.is_in([RunStatus::Waiting, RunStatus::Queued]))
        .get()
        .await?;
    runs.sort_by_key(|run| run.id);

    Ok(runs)
}

/// Those in the conversation the nano is loaded for.
async fn open_here(nano: &Nano) -> laravel::Result<Vec<Run>> {
    let chat = groups::chat_of(nano).await?;
    let mut runs = open(nano).await?;
    runs.retain(|run| run.conversation() == chat);

    Ok(runs)
}

/// The step a run waits on, if the nano is still in that chat.
async fn step_of(nano: &Nano, run: &Run) -> laravel::Result<Option<(Nano, Step)>> {
    let Some(message_id) = run.waits_in else {
        return Ok(None);
    };
    let Some(nano) = groups::present(nano, run.conversation()).await? else {
        return Ok(None);
    };

    Ok(Step::load(&nano, message_id).await?.map(|step| (nano, step)))
}

/// Whether a nano's browser may have been used since its owner was asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moved {
    No,
    /// Only a command ran, and whether that gets to the browser depends on the computer's image.
    IfCommandsCan,
    Yes,
}

/// Make room for `run` in the conversation: set aside every other step that waits, and bring its own
/// back if its owner answered it. Call it in the transaction that uses up the answer.
///
/// Returns what may have used the browser since its owner was asked.
pub async fn make_way(nano: &Nano, run: &Run) -> laravel::Result<Moved> {
    let others: Vec<_> = open_here(nano)
        .await?
        .into_iter()
        .filter(|other| other.id != run.id)
        .collect();

    // A run may have been cut off in the middle of a step. Once anything comes after that, its calls
    // can't get their results any more...
    let mut transcript = Transcript::load(nano).await?;
    let latest = transcript.latest_reply();
    let is_open = |run: &Run| run.waits_in.is_some() && run.waits_in == latest;

    if !is_open(run) && !others.iter().any(is_open) {
        transcript.settle_interrupted_calls(nano).await?;
    }

    for other in others {
        set_aside(nano, &other).await?;
    }

    if let (Some(_), Some(message_id)) = (run.approved, run.waits_in)
        && let Some(step) = Step::load(nano, message_id).await?
    {
        let hands_over = step
            .message
            .tool_calls()
            .any(|call| Declared::needs_their_hands(&call.name));
        let moved =
            if run.browser_taken || hands_over || called_since(nano, message_id, &Declared::MOVE_THE_BROWSER).await? {
                Moved::Yes
            } else if called_since(nano, message_id, &Declared::RUN_COMMANDS).await?
                || subagents_worked_since(nano, message_id).await?
            {
                Moved::IfCommandsCan
            } else {
                Moved::No
            };

        // Otherwise nothing came after it, so it's the latest step already...
        if step.set_aside().is_some() {
            step.move_to_the_end(nano).await?;
        }

        return Ok(moved);
    }

    Ok(Moved::No)
}

/// Remember that a nano's owner takes control of its browser. Call it before they can do anything
/// there, while nothing else can act on the nano. Every step that waits by then was asked about before,
/// in any chat, because they all share one browser.
pub async fn browser_taken(nano: &Nano) -> laravel::Result<()> {
    Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .filter(Run::waits_in.is_not_null())
        .update()
        .browser_taken(true)
        .await?;

    Ok(())
}

/// Whether one of a nano's subagents is at work, or was since a question. A command of it may have begun
/// before that, and then its call comes before the question too.
async fn subagents_worked_since(nano: &Nano, message_id: u64) -> laravel::Result<bool> {
    let nano_id = nano.id;
    let found = db::query!(
        "SELECT COUNT(*) FROM runs WHERE nano_id = {nano_id} AND subagent_id IS NOT NULL AND (
            status = 'running' OR attempts > 0 AND unixepoch(updated_at) >= (
                SELECT unixepoch(created_at) FROM agent_conversation_messages WHERE id = {message_id}
            )
        )"
    )
    .scalar::<i64>()
    .await?;

    Ok(found.unwrap_or_default() > 0)
}

async fn called_since(nano: &Nano, message_id: u64, tools: &[&str]) -> laravel::Result<bool> {
    let nano_id = nano.id;
    // A call has its tool's name in quotes. Text can't, because the quotes would be escaped there...
    let tools: Vec<_> = tools.iter().map(|tool| format!("\"{tool}\"")).collect();
    let tools = serde_json::to_string(&tools)?;
    let calls = db::query!(
        "SELECT COUNT(*) FROM agent_conversation_messages AS messages, json_each({tools}) AS tools
        WHERE messages.conversation_id IN (
            SELECT conversation_id FROM nanos WHERE id = {nano_id}
            UNION ALL SELECT conversation_id FROM side_chats WHERE nano_id = {nano_id}
            UNION ALL SELECT conversation_id FROM seats WHERE nano_id = {nano_id}
            UNION ALL SELECT conversation_id FROM subagents WHERE nano_id = {nano_id}
        ) AND messages.id > {message_id}
        AND messages.role = 'assistant' AND instr(messages.payload, tools.value) > 0"
    )
    .scalar::<i64>()
    .await?;

    Ok(calls.unwrap_or_default() > 0)
}

async fn set_aside(nano: &Nano, run: &Run) -> laravel::Result<()> {
    let Some(message_id) = run.waits_in else {
        return Ok(());
    };
    let Some(step) = Step::load(nano, message_id).await? else {
        return Ok(());
    };

    if step.set_aside().is_some() {
        return Ok(());
    }

    let results: Vec<_> = step.open_calls().cloned().map(still_open).collect();

    if results.is_empty() {
        return Ok(());
    }

    // By the time it's answered, what this run read may be out of sight...
    let seen = approvals::sight_of(nano, message_id, run.updated_at).await?;
    unread_tools::carry_over(run, &seen.runs).await?;

    if !run.outside && (seen.outside || Transcript::load(nano).await?.brings_outside()) {
        Run::query()
            .filter(Run::id.eq(run.id))
            .update()
            .outside(true)
            .repeats_outside(true)
            .await?;
    }

    write_results(nano, &step.row, results, SET_ASIDE).await
}

/// Settle a run's step because its owner won't answer it any more. It never ran. `nano` is the one
/// from its own chat, wherever the run is.
pub async fn close(nano: &Nano, run: &Run) -> laravel::Result<()> {
    if run.waits_in.is_none() {
        return Ok(());
    }

    if let Some((nano, step)) = step_of(nano, run).await? {
        let results: Vec<_> = step.open_calls().cloned().map(declined).collect();

        if let Some(row) = step.set_aside() {
            db::table(MESSAGES)
                .filter(db::col("id").eq(row.id))
                .update(values! {
                    status: "completed",
                    payload: serde_json::to_string(&Message::tool_results(results))?,
                })
                .await?;
        } else if !results.is_empty() {
            write_results(&nano, &step.row, results, "completed").await?;
        }
    }

    Run::query()
        .filter(Run::id.eq(run.id))
        .update()
        .waits_in(None::<u64>)
        .approved(None::<bool>)
        .await?;

    Ok(())
}

/// Settle the step of every run that waits, for a nano that stops for good.
pub async fn close_all(nano: &Nano) -> laravel::Result<()> {
    for run in open(nano).await? {
        close(nano, &run).await?;
    }

    Ok(())
}

/// A call that another run of the same nano waits on.
pub struct Elsewhere {
    pub call: PendingApproval,
    /// Whether it came from the owner's own words, with nothing from outside in sight.
    pub is_owners: bool,
    /// Whether only one of the two is in a side chat, or each in another one. What's answered there never gets here.
    pub is_apart: bool,
    /// Which version of a connected tool it's for.
    pub version: Option<String>,
}

/// The calls that this nano's other runs for the same person still wait on. What it asked someone else
/// says nothing about this person's answer, and isn't for the model that checks for them.
pub async fn elsewhere(nano: &Nano, run: &Run) -> laravel::Result<Vec<Elsewhere>> {
    let mut calls = Vec::new();

    // What a guest had it do is nothing that this person asked for...
    let theirs = |other: &Run| {
        other.id != run.id
            && Person::from(other) == Person::from(run)
            && other.guest_id.is_none()
            && run.guest_id.is_none()
    };
    // Its own chat isn't always the one it's loaded for...
    let nano = &Nano::find_or_fail(nano.id).await?;

    for other in open(nano).await?.into_iter().filter(theirs) {
        if let Some((_, step)) = step_of(nano, &other).await? {
            let is_marked = other.outside || unread_tools::were_told(&[other.id]).await?;
            let is_owners = other.is_owners_words() && !is_marked;

            calls.extend(step.pending().into_iter().map(|call| Elsewhere {
                version: approvals::version_asked_about(&other, &call.id),
                call,
                is_owners,
                is_apart: other.room.in_side() != run.room.in_side(),
            }));
        }
    }

    Ok(calls)
}

/// Whether a nano waits for its owner to use its browser, to give it a login for the page there, or to say yes to a payment.
pub async fn has_takeover(nano: &Nano) -> laravel::Result<bool> {
    let steps = open(nano).await?;
    let mut asked = steps
        .iter()
        .filter_map(|run| run.review.as_ref())
        .flat_map(|items| items.iter());

    Ok(asked.any(|item| Declared::needs_their_hands(&item.tool)))
}

/// The latest step that waits in this chat, or 0. A run read everything before it, and isn't done with it.
pub async fn latest(nano: &Nano) -> laravel::Result<u64> {
    let steps = open_here(nano).await?;

    Ok(steps.into_iter().filter_map(|run| run.waits_in).max().unwrap_or(0))
}

/// They say whose they are like the step does, or a routine's would look like part of the chat.
async fn write_results(nano: &Nano, step: &Row, results: Vec<ToolResult>, status: &str) -> laravel::Result<()> {
    db::table(MESSAGES)
        .insert(values! {
            conversation_id: nano.conversation_id.as_str(),
            agent: "NanoAgent",
            role: "tool",
            status: status,
            content: "",
            payload: serde_json::to_string(&Message::tool_results(results))?,
            meta: step.meta.as_deref(),
            created_at: laravel::now(),
        })
        .await?;

    Ok(())
}

fn still_open(call: ToolCall) -> ToolResult {
    let output = if Declared::needs_their_hands(&call.name) {
        format!("{STILL_OPEN} {LEAVE_THE_PAGE}")
    } else {
        STILL_OPEN.to_owned()
    };

    ToolResult {
        output: ToolOutput::text(output),
        ..declined(call)
    }
}
