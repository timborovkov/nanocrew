use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};

use laravel::ai::{ContentPart, Message, PendingApproval, Role, ToolCall, ToolOutput, ToolResult};
use laravel::db::{self, values};
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::actions::app_offers::offered;
use crate::actions::deliveries::CUT_SHORT;
use crate::actions::people::{self, Writer};
use crate::actions::questions::Shown;
use crate::actions::replies::{self, Quote};
use crate::actions::uploads::Sent;
use crate::actions::{artifact_problems, groups, runs};
use crate::ai::skills::sent_with;
use crate::models::{ChatId, Nano, Person, Run, Trigger};
use crate::services::approvals::{Declared, is_connected};
use crate::services::mcp::schemas::SEPARATOR;

/// How many messages a chat shows, besides what the nano's routines did.
const MAX_ROWS: u64 = 200;

/// How many messages to show on each side of an earlier one.
const AROUND: u64 = 20;

/// The status of results that only say a call still waits for the owner.
pub const SET_ASIDE: &str = "set_aside";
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
        /// The exchange with another nano that this is part of.
        exchange_id: Option<u64>,
        /// The routine it belongs to.
        routine: Option<String>,
        /// The skill its owner picked for it.
        skill: Option<String>,
        /// Someone else wrote it, and the owner passed it on.
        forwarded: bool,
        /// The option of the nano's question they clicked to send this. `text` is empty then.
        picked: Option<String>,
        files: Vec<Sent>,
        /// The message this one answers.
        replies: Vec<Quote>,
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
    /// The run it belongs to, so a page can fold everything one did.
    pub run_id: Option<u64>,
    pub id: String,
    pub tool: String,
    pub arguments: Value,
    pub output: Option<ToolOutput>,
    pub failed: bool,
    pub denied: bool,
    /// Whether it was for someone else, and what it says is only for them.
    pub private: bool,
    /// What's left of a card with an app on it, for anyone who can't connect that.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offered: Option<Offered>,
    /// How the question it asked stands, for whoever it asked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub question: Option<Shown>,
}

/// An app that someone else can connect.
#[derive(Debug, Clone, Serialize)]
pub struct Offered {
    name: String,
    /// Whose turn it is.
    person: String,
}

impl ToolUse {
    /// The page or other artifact this made or changed, which the chat names, and whether it was made here. Only then
    /// its card shows some of it.
    pub fn saved_page(&self) -> Option<(u64, bool)> {
        let output = self.output.as_ref().filter(|_| saves_page(&self.tool))?;
        let is_made = matches!(self.tool.as_str(), "make_page" | "make_artifact");

        Some((page_in(output)?, is_made))
    }
}

/// Whether a tool makes or changes a page or another artifact.
pub fn saves_page(tool: &str) -> bool {
    matches!(tool, "make_page" | "change_page" | "make_artifact" | "change_artifact")
}

/// The one that those say they saved.
pub fn page_in(output: &ToolOutput) -> Option<u64> {
    match output {
        ToolOutput::Json(output) => output["page"].as_u64(),
        _ => None,
    }
}

/// What a nano has done in the current step, before the framework saves it.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Draft {
    /// Only goes up, so a page can tell which of two drafts is newer.
    pub version: u64,
    pub run_id: Option<u64>,
    pub text: String,
    pub tools: Vec<ToolUse>,
    /// Who the nano is working for.
    #[serde(skip)]
    pub person: Option<Person>,
    /// Whether one of its subagents writes it.
    #[serde(skip)]
    pub is_subagents: bool,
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

#[derive(db::FromRow)]
pub struct Hidden {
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
    exchange_id: Option<u64>,
    routine: Option<String>,
    /// Only on messages from before those had a run.
    user_id: Option<u64>,
    forwarded: Option<bool>,
    picked: Option<String>,
    started: Option<Vec<String>>,
    #[serde(default)]
    edited: Vec<Edited>,
}

/// What a call ran with, because its owner changed it on the card.
#[derive(Deserialize)]
struct Edited {
    call: String,
    arguments: Value,
}

struct Saved {
    id: u64,
    message: Message,
    /// What the owner wrote. The model may have been told more, such as where files are.
    said: String,
    trigger: Trigger,
    run_id: Option<u64>,
    exchange_id: Option<u64>,
    /// Its results only say that the calls still wait.
    set_aside: bool,
    awaiting_approval: bool,
    /// Whether it broke off before it was finished.
    cut_short: bool,
    routine: Option<String>,
    user_id: Option<u64>,
    forwarded: bool,
    picked: Option<String>,
    /// The IDs of its calls that began to run. Messages from before that was saved don't say.
    started: Option<Vec<String>>,
    /// Those of them that ran with something else than the nano wrote.
    edited: Vec<Edited>,
    at: Timestamp,
}

impl Saved {
    /// Whether a page leaves it out: what the nano read about its subagents, which have lines of their own, or
    /// before it looked back, and a reply to that or in a routine that says there's nothing to say.
    fn is_left_out(&self, may_pass: &HashSet<u64>) -> bool {
        let is_told = self.trigger == Trigger::Report || self.trigger.looks_back();

        (is_told || self.routine.is_some())
            && match self.message.role {
                Role::User => is_told,
                Role::Assistant => {
                    let text = self.message.text();
                    // Only one that broke off can be the beginning of a pass. "NO" may be all there is to say...
                    let broke_off = self.cut_short && self.run_id.is_some_and(|id| may_pass.contains(&id));

                    self.message.tool_calls().next().is_none()
                        && (groups::is_pass(&text) || broke_off && groups::may_be_a_pass(&text))
                }
                _ => false,
            }
    }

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

    fn brings_outside(&self) -> bool {
        self.trigger.brings_outside()
            || self.message.content.iter().any(|part| match part {
                ContentPart::ToolResult(result) => Declared::showed_outside(result),
                ContentPart::Attachment(_) => true,
                _ => false,
            })
    }

    /// The skill its owner picked for it.
    fn skill(&self) -> Option<String> {
        self.skill_with(&self.said)
    }

    /// A mail, a text message or an artifact never picks one, whatever it looks like.
    fn skill_with(&self, said: &str) -> Option<String> {
        if self.trigger.is_unproven() || self.trigger == Trigger::Artifact {
            return None;
        }

        sent_with(said, &self.message.text()).map(str::to_owned)
    }

    /// The name of whoever it was for, if that's not this person.
    fn other(&self, viewer: Person, writers: &HashMap<u64, Writer>) -> Option<String> {
        self.person(writers)
            .filter(|(writer, _)| *writer != viewer.id())
            .map(|(_, name)| name.unwrap_or("Someone else").to_owned())
    }

    /// Add what the chat shows of it. `said` is what was written, if it's a message.
    fn show(
        &self,
        said: &str,
        writer: Option<&str>,
        files: &HashMap<u64, Vec<Sent>>,
        quotes: &HashMap<u64, Vec<Quote>>,
        entries: &mut Vec<Entry>,
    ) {
        if self.message.role == Role::User {
            let run_id = self.asked_by();
            let said = if self.trigger == Trigger::Recovery {
                runs::why_it_went_on(said)
            } else {
                said
            };

            entries.push(Entry::Said {
                key: self.key(),
                by: Role::User,
                writer: writer.map(ToOwned::to_owned),
                text: said.to_owned(),
                trigger: self.trigger,
                exchange_id: self.exchange_id,
                routine: self.routine.clone(),
                skill: self.skill_with(said),
                forwarded: self.forwarded,
                picked: self.picked.clone().filter(|_| run_id.is_some()),
                files: run_id.and_then(|id| files.get(&id).cloned()).unwrap_or_default(),
                replies: run_id.and_then(|id| quotes.get(&id).cloned()).unwrap_or_default(),
                at: self.at,
            });

            return;
        }

        for (key, part) in self.shown() {
            match part {
                ContentPart::Text { text } => entries.push(Entry::Said {
                    key,
                    by: self.message.role,
                    writer: None,
                    text: text.clone(),
                    trigger: self.trigger,
                    exchange_id: None,
                    routine: self.routine.clone(),
                    skill: None,
                    forwarded: false,
                    picked: None,
                    files: Vec::new(),
                    replies: Vec::new(),
                    at: self.at,
                }),
                ContentPart::ToolCall(call) => {
                    let mut call = call.clone();

                    // Its result says so too, but only once its whole step is done...
                    if let Some(edited) = self.edited.iter().find(|edited| edited.call == call.id) {
                        call.arguments.clone_from(&edited.arguments);
                    }

                    // Its own ID may come back in a later message...
                    entries.push(Entry::Used(ToolUse::new(key, self.run_id, call)));
                }
                ContentPart::ToolResult(result) => record_result(entries, result),
                _ => {}
            }
        }
    }

    /// The key of the first thing it shows in the chat.
    fn first_key(&self) -> Option<String> {
        if self.message.role == Role::User {
            return Some(self.key());
        }

        self.shown()
            .find(|(_, part)| !matches!(part, ContentPart::ToolResult(_)))
            .map(|(key, _)| key)
    }

    /// What's in it for the chat, each with its key. Texts and calls are counted on their own, so a
    /// text keeps its key when the calls next to it move.
    fn shown(&self) -> impl Iterator<Item = (String, &ContentPart)> {
        let (mut texts, mut calls) = (0, 0);

        self.message.content.iter().filter_map(move |part| {
            let key = match part {
                ContentPart::Text { text } if !text.is_empty() => {
                    texts += 1;
                    replies::key_of_text(self.id, texts - 1)
                }
                ContentPart::ToolCall(_) => {
                    calls += 1;
                    format!("{}-call-{}", self.id, calls - 1)
                }
                ContentPart::ToolResult(_) => String::new(),
                _ => return None,
            };

            Some((key, part))
        })
    }

    /// The key of a message from the owner, or of whatever started a run.
    fn key(&self) -> String {
        self.asked_by()
            .map_or_else(|| replies::key_of_text(self.id, 0), replies::key_of_run)
    }
}

/// Part of a chat that `Transcript::load` leaves out.
pub struct Part {
    pub transcript: Transcript,
    /// The key of what comes after it in the chat, if anything does.
    pub before: Option<String>,
    /// Whether more is left out between it and what's around it.
    pub gap_before: bool,
    pub gap_after: bool,
}

/// See `Transcript::subagent_calls`.
#[derive(Default)]
pub struct SubagentCalls {
    pub started: Vec<String>,
    pub written_to: Vec<u64>,
}

impl SubagentCalls {
    pub fn add(&mut self, others: Self) {
        self.started.extend(others.started);
        self.written_to.extend(others.written_to);
    }
}

pub struct Transcript {
    messages: Vec<Saved>,
    /// Whose conversation it is.
    chat: ChatId,
    awaiting_approval: bool,
    /// The reports here that broke off and might have had nothing to say.
    may_pass: HashSet<u64>,
}

static DRAFT_VERSION: AtomicU64 = AtomicU64::new(1);

/// A skill is its owner's, so its steps are too, and so are a login, a code workplace and a computer of their own. Only whoever was offered an app can connect it, and the
/// answer to that may say what they have connected. What a nano asks is for whoever it asks. The steps of a subagent are for its person. What's read again
/// may be from any of these, or from a connected tool. A link that an app sent can let anyone in. How a pull request stands was read with their token. What's found in a chat says who their owner is.
/// Which providers someone has is theirs to know too.
const PERSONAL_TOOLS: [&str; 39] = [
    "ask_question",
    "ask_owner",
    "read_result",
    "search_chat",
    "read_chat",
    "find_tools",
    "use_skill",
    "save_skill",
    "change_skill",
    "offer_app",
    "save_linked_file",
    "look_at_subagents",
    "stop_subagent",
    "join_meeting",
    "leave_meeting",
    "read_transcript",
    "place_call",
    "read_mail",
    "answer_mail",
    "write_mail",
    "list_logins",
    "sign_in",
    "start_coding",
    "continue_coding",
    "stop_coding",
    "list_code_workplaces",
    "find_repositories",
    "add_code_workplace",
    "change_code_workplace",
    "delete_code_workplace",
    "request_login",
    "list_payment_cards",
    "pay",
    "report_work",
    "run_on_computer",
    "check_on_computer",
    "stop_on_computer",
    "show_pull_request",
    "list_models",
];

/// Whether everyone who uses a nano may see what one call was given and what came of it, and not only
/// the person it worked for.
pub fn is_public(tool: &str, answered: bool, denied: bool) -> bool {
    !is_connected(tool) && !PERSONAL_TOOLS.contains(&tool) && answered && !denied
}

/// Take out what's only for a run's person, before others or their models see what came of a call: what a picture
/// cost, why there is none, which can be their spending limit, and what went wrong in an artifact they had open.
pub fn keep_private(tool: &str, failed: bool, output: &mut ToolOutput) {
    if tool == "look_at_page" {
        if let ToolOutput::Json(told) = output {
            artifact_problems::leave_out_reported(told);
        }

        return;
    }

    if tool != "make_picture" {
        return;
    }

    if failed {
        *output = ToolOutput::text("That didn't work.");
    } else if let ToolOutput::Json(Value::Object(told)) = output {
        told.remove("cost");
    }
}

/// The same for whose model a nano was given. Which providers someone has is only for them.
pub fn keep_providers_private(tool: &str, arguments: &mut Value, output: Option<&mut ToolOutput>) {
    if matches!(tool, "create_nano" | "change_nano")
        && let Some(arguments) = arguments.as_object_mut()
    {
        arguments.remove("provider");
    }

    if tool == "list_nanos"
        && let Some(ToolOutput::Json(told)) = output
    {
        let nanos = told.get_mut("nanos").and_then(Value::as_array_mut);

        for nano in nanos.into_iter().flatten().filter_map(Value::as_object_mut) {
            nano.remove("provider");
        }
    }
}

/// What others see a tool called. Which connection it's from is only for whoever has that.
pub fn name_for_others(tool: &str) -> &str {
    tool.split_once(SEPARATOR).map_or(tool, |(_, name)| name)
}

impl ToolUse {
    fn new(key: String, run_id: Option<u64>, mut call: ToolCall) -> Self {
        only_fields(&mut call.arguments);

        // The artifact has these, and a chat with every version of one in it would take long to load...
        if matches!(call.name.as_str(), "make_artifact" | "change_artifact") {
            shorten(&mut call.arguments, "source");

            let edits = call.arguments.get_mut("edits").and_then(Value::as_array_mut);

            for edit in edits.into_iter().flatten() {
                shorten(edit, "find");
                shorten(edit, "replace");
            }
        }

        Self {
            key,
            run_id,
            id: call.id,
            tool: call.name,
            arguments: call.arguments,
            output: None,
            failed: false,
            denied: false,
            private: false,
            offered: None,
            question: None,
        }
    }

    /// What someone other than its run's person gets to see. What was done on the computer is there for
    /// everyone, but not what was only asked for, and never what went to or came from a connected server.
    /// `person` is who it was for, if there's a name to go by.
    fn for_others(mut self, person: Option<&str>) -> Self {
        if is_public(&self.tool, self.output.is_some(), self.denied) {
            if let Some(output) = &mut self.output {
                keep_private(&self.tool, self.failed, output);
            }

            keep_providers_private(&self.tool, &mut self.arguments, self.output.as_mut());

            return self;
        }

        Self {
            offered: person.and_then(|person| {
                Some(Offered {
                    name: offered(&self.tool, self.output.as_ref()?)?.name(),
                    person: person.to_owned(),
                })
            }),
            tool: name_for_others(&self.tool).to_owned(),
            arguments: json!({}),
            output: self.output.map(|_| ToolOutput::text("")),
            private: true,
            ..self
        }
    }

    fn finish(&mut self, result: &ToolResult) {
        let mut output = result.output.clone();

        // What its owner made of it is what it ran with...
        if !Declared::editable(&self.tool).is_empty() {
            self.arguments.clone_from(&result.arguments);
            only_fields(&mut self.arguments);
        }

        if let ToolOutput::Json(value) = &mut output
            && self.tool == "look_at_page"
        {
            shorten(value, "source");
        }

        self.output = Some(output);
        self.failed = result.failed;
        self.denied = result.denied;
    }
}

/// Say only how many characters a text has.
/// A call that a model wrote so badly that nobody can read it is saved as plain text. The page and the
/// providers expect fields, so it has none. Its result says what was wrong.
pub fn only_fields(arguments: &mut Value) {
    if !arguments.is_object() {
        *arguments = json!({});
    }
}

fn shorten(value: &mut Value, field: &str) {
    if let Some(text) = value.get_mut(field)
        && let Some(length) = text.as_str().map(|text| text.chars().count())
    {
        *text = json!(length);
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

    /// The part of it that this person may see.
    pub fn seen_by(mut self, person: Person) -> Self {
        if self.person != Some(person) {
            if self.is_subagents {
                // It's a step like any other until it's the result...
                self.text.clear();
            }

            self.tools = self.tools.into_iter().map(|used| used.for_others(None)).collect();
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
        let rows = db::query!(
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
            SELECT id, role, status, content, payload, meta, created_at FROM agent_conversation_messages
            WHERE id IN (
                SELECT id FROM (
                    SELECT id FROM agent_conversation_messages
                    WHERE conversation_id = {conversation_id} AND json_extract(meta, '$.routine') IS NULL
                    AND json_extract(meta, '$.quiet') IS NULL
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
                                AND (prompt_saved OR status IN ('running', 'waiting')) AND quiet = 0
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

        Self::of(nano, saved(rows)?).await
    }

    /// The chat as it was right after this message, without what routines did.
    pub async fn until(nano: &Nano, message_id: u64) -> laravel::Result<Self> {
        let rows = rows_of(nano)
            .filter(db::col("id").le(message_id))
            .filter(db::raw!("json_extract(meta, '$.routine') IS NULL"));

        Self::of(nano, saved(newest(rows, MAX_ROWS).await?)?).await
    }

    /// The run that wrote a message, if that's known.
    pub async fn writer_of(nano: &Nano, message_id: u64) -> laravel::Result<Option<u64>> {
        let row = rows_of(nano)
            .filter(db::col("id").eq(message_id))
            .first::<Row>()
            .await?;

        Ok(match row {
            Some(row) => saved(vec![row])?.first().and_then(|saved| saved.run_id),
            None => None,
        })
    }

    /// The messages around one that isn't here, as far as the ones that are. Nothing if it is here.
    pub async fn around(&self, nano: &Nano, message_id: u64) -> laravel::Result<Option<Part>> {
        let place = self.messages.partition_point(|saved| saved.id < message_id);

        if self.messages.get(place).is_some_and(|saved| saved.id == message_id) {
            return Ok(None);
        }

        let previous = place.checked_sub(1).map_or(0, |index| self.messages[index].id);
        let next = self.messages.get(place).map_or(u64::MAX >> 1, |saved| saved.id);
        let between = || {
            rows_of(nano)
                .filter(db::col("id").gt(previous))
                .filter(db::col("id").lt(next))
        };

        let mut rows = newest(between().filter(db::col("id").le(message_id)), AROUND).await?;
        let gap_before = previous > 0
            && match rows.first() {
                Some(first) => between().filter(db::col("id").lt(first.id)).exists().await?,
                None => false,
            };
        let mut after = between()
            .filter(db::col("id").gt(message_id))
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

        Ok(Some(Part {
            transcript: Self::of(nano, saved(rows)?).await?,
            before: self.messages[place..].iter().find_map(Saved::first_key),
            gap_before,
            gap_after: end < all,
        }))
    }

    async fn of(nano: &Nano, messages: Vec<Saved>) -> laravel::Result<Self> {
        Ok(Self {
            may_pass: may_pass(&messages).await?,
            chat: groups::chat_of(nano).await?,
            awaiting_approval: messages
                .iter()
                .rfind(|saved| saved.message.role == Role::Assistant)
                .is_some_and(|saved| saved.awaiting_approval),
            messages,
        })
    }

    /// What the chat this nano is loaded for shows this person of each of these messages, without files and quotes. Each comes
    /// with the message it's in. Nothing that a quiet run left is there.
    pub async fn said(nano: &Nano, ids: Vec<u64>, viewer: Person) -> laravel::Result<Vec<(u64, Entry)>> {
        let rows = rows_of(nano)
            .filter(db::col("id").is_in(ids))
            .filter(db::raw!("json_extract(meta, '$.quiet') IS NULL"))
            .get::<Row>()
            .await?;
        // On their own, because none comes right after another...
        let messages = rows
            .into_iter()
            .map(|row| saved(vec![row]))
            .collect::<laravel::Result<Vec<_>>>()?;
        let messages: Vec<Saved> = messages.into_iter().flatten().collect();
        let may_pass = may_pass(&messages).await?;
        let asked: Vec<u64> = messages.iter().filter_map(Saved::asked_by).collect();
        let writers = people::writers(&asked).await?;
        let prompts = Run::query()
            .filter(Run::nano_id.eq(nano.id))
            .filter(Run::id.is_in(asked))
            .get()
            .await?
            .into_iter()
            .map(|run| (run.id, run.prompt))
            .collect();
        let chat = groups::chat_of(nano).await?;

        Ok(messages
            .into_iter()
            .flat_map(|saved| {
                let id = saved.id;
                let alone = Self {
                    messages: vec![saved],
                    chat,
                    awaiting_approval: false,
                    may_pass: may_pass.clone(),
                };
                let entries = alone.entries(viewer, &writers, &HashMap::new(), &HashMap::new(), &prompts, &[]);

                entries.into_iter().map(move |entry| (id, entry))
            })
            .collect())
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

    /// Whether this person turned down exactly this call with `reason` since anyone last said something.
    pub fn was_refused(
        &self,
        tool: &str,
        arguments: &Value,
        reason: &str,
        person: Person,
        writers: &HashMap<u64, Writer>,
    ) -> bool {
        self.messages
            .iter()
            .rev()
            .take_while(|saved| saved.message.role != Role::User)
            .filter(|saved| saved.person(writers).is_some_and(|(id, _)| id == person.id()))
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

    pub fn chat(&self) -> ChatId {
        self.chat
    }

    /// The skills their owner picked, each with the run it was for.
    pub fn picked_skills(&self) -> Vec<(u64, String)> {
        self.messages
            .iter()
            .filter_map(|saved| Some((saved.asked_by()?, saved.skill()?)))
            .collect()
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

    /// When anyone but this person last wrote a message here, or had work done.
    pub fn others_since(&self, person: Person, writers: &HashMap<u64, Writer>) -> Option<Timestamp> {
        self.messages
            .iter()
            .filter(|saved| saved.person(writers).is_some_and(|(writer, _)| writer != person.id()))
            .map(|saved| saved.at)
            .max()
    }

    /// Whether anything here was written by someone other than the owner and the nano. A call that was
    /// turned down never ran, so it brought nothing in.
    pub fn brings_outside(&self) -> bool {
        self.messages.iter().any(Saved::brings_outside)
    }

    /// When the last of that was read.
    pub fn outside_since(&self) -> Option<Timestamp> {
        let brought = self.messages.iter().filter(|saved| saved.brings_outside());

        brought.map(|saved| saved.at).max()
    }

    /// The runs of routines that aren't here, oldest first. This counts every run there ever was, so
    /// only the page asks for it.
    pub async fn hidden(&self, nano: &Nano) -> laravel::Result<Vec<Hidden>> {
        let routines = self.messages.iter().filter(|saved| saved.routine.is_some());

        not_shown(nano, routines.filter_map(Saved::asked_by).collect()).await
    }

    /// What to show this person, with the files that came with each run's message, and the message it
    /// answers.
    pub fn entries(
        &self,
        viewer: Person,
        writers: &HashMap<u64, Writer>,
        files: &HashMap<u64, Vec<Sent>>,
        quotes: &HashMap<u64, Vec<Quote>>,
        prompts: &HashMap<u64, String>,
        hidden: &[Hidden],
    ) -> Vec<Entry> {
        let mut hidden = hidden.iter().peekable();
        let mut entries = Vec::new();
        let mut of_others = HashMap::new();

        for saved in self
            .messages
            .iter()
            .filter(|saved| !saved.set_aside && !saved.is_left_out(&self.may_pass))
        {
            while let Some(runs) = hidden.next_if(|runs| saved.asked_by().is_some_and(|run_id| run_id > runs.newest)) {
                entries.push(runs.entry());
            }

            let other = saved.other(viewer, writers);
            // Until it's tidied up, the saved text is all that the model was told...
            let said = saved.asked_by().and_then(|id| prompts.get(&id)).unwrap_or(&saved.said);
            let before = entries.len();

            saved.show(said, other.as_deref(), files, quotes, &mut entries);

            if let Some(other) = other {
                of_others.extend((before..entries.len()).map(|index| (index, other.clone())));
            }
        }

        entries.extend(hidden.map(Hidden::entry));

        for_viewer(entries, &of_others)
    }

    /// What a nano did in a group on its way to each answer, as this person may see it. The answers
    /// themselves, and what people wrote, are the group's own messages. One that broke off never became
    /// a message, so it's here, unless the nano was staying out of it in one of the runs that `may_pass`.
    pub fn steps(
        &self,
        viewer: Person,
        writers: &HashMap<u64, Writer>,
        may_pass: &HashSet<u64>,
    ) -> Vec<(Timestamp, Entry)> {
        let mut entries = Vec::new();
        let mut times = Vec::new();
        let mut of_others = HashMap::new();
        // What it said along with a call stays behind when the call moves, and isn't the answer...
        let last_of_run: HashMap<_, _> = self.messages.iter().map(|saved| (saved.run_id, saved.id)).collect();
        let is_answer = |saved: &Saved| {
            saved.message.role == Role::Assistant
                && !saved.cut_short
                && saved.message.tool_calls().next().is_none()
                && last_of_run.get(&saved.run_id) == Some(&saved.id)
        };
        let is_pass = |saved: &Saved| {
            saved.cut_short
                && saved.run_id.is_some_and(|id| may_pass.contains(&id))
                && saved.message.tool_calls().next().is_none()
                && groups::may_be_a_pass(&saved.message.text())
        };
        let is_from_group = |saved: &Saved| saved.message.role == Role::User && saved.trigger != Trigger::Answer;

        for saved in &self.messages {
            if saved.set_aside || is_from_group(saved) || is_answer(saved) || is_pass(saved) {
                continue;
            }

            let other = saved.other(viewer, writers);

            saved.show(&saved.said, None, &HashMap::new(), &HashMap::new(), &mut entries);

            if let Some(other) = other {
                of_others.extend((times.len()..entries.len()).map(|index| (index, other.clone())));
            }

            times.resize(entries.len(), saved.at);
        }

        times.into_iter().zip(for_viewer(entries, &of_others)).collect()
    }

    /// The exchanges with other nanos that this part of the conversation mentions.
    pub fn exchange_ids(&self) -> Vec<u64> {
        let brought = self.messages.iter().filter_map(|saved| saved.exchange_id);
        let results = self.messages.iter().flat_map(|saved| &saved.message.content);

        brought
            .chain(results.filter_map(|part| match part {
                ContentPart::ToolResult(result) => exchange_in(result),
                _ => None,
            }))
            .collect()
    }

    /// What its calls say about subagents: the IDs of those that started one, and of each subagent the nano
    /// wrote to later. In older chats `split_off` started them.
    pub fn subagent_calls(&self) -> SubagentCalls {
        let parts = self.messages.iter().flat_map(|saved| &saved.message.content);
        let mut calls = SubagentCalls::default();

        for part in parts {
            if let ContentPart::ToolCall(call) = part {
                match call.name.as_str() {
                    "start_subagent" | "split_off" => calls.started.push(call.id.clone()),
                    "message_subagent" => calls.written_to.extend(call.arguments["id"].as_u64()),
                    _ => {}
                }
            }
        }

        calls
    }

    /// The sessions of coding agents that the nano began or went on with here.
    pub fn coding_sessions(&self) -> Vec<u64> {
        let parts = self.messages.iter().flat_map(|saved| &saved.message.content);

        parts
            .filter_map(|part| match part {
                ContentPart::ToolResult(ToolResult {
                    name,
                    output: ToolOutput::Json(value),
                    ..
                }) if matches!(name.as_str(), "start_coding" | "continue_coding") => value["session"].as_u64(),
                _ => None,
            })
            .collect()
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
    /// has a call without a result. One that never began may have been waiting for a yes.
    pub async fn settle_interrupted_calls(&mut self, nano: &Nano) -> laravel::Result<()> {
        // One result would count for every call with the same ID...
        self.repair_call_ids().await?;

        let Some(calls) = self
            .messages
            .iter()
            .rfind(|saved| saved.message.role == Role::Assistant)
        else {
            return Ok(());
        };
        let results: Vec<_> = self
            .unanswered_calls()
            .into_iter()
            .map(|call| {
                let began = calls.started.as_ref().is_none_or(|started| started.contains(&call.id));
                let edited = calls.edited.iter().find(|edited| edited.call == call.id);

                match edited {
                    _ if !began => declined(call),
                    Some(edited) => interrupted_after_edit(call, &edited.arguments),
                    None => interrupted(call),
                }
            })
            .collect();

        if results.is_empty() {
            return Ok(());
        }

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

/// The runs of these messages that broke off and might have had nothing to say.
async fn may_pass(messages: &[Saved]) -> laravel::Result<HashSet<u64>> {
    let broke_off: Vec<u64> = messages
        .iter()
        .filter(|saved| saved.cut_short && (saved.trigger == Trigger::Report || saved.routine.is_some()))
        .filter_map(|saved| saved.run_id)
        .collect();

    if broke_off.is_empty() {
        return Ok(HashSet::new());
    }

    let runs = Run::query()
        .filter(Run::id.is_in(broke_off))
        .filter(Run::may_pass.eq(true))
        .get()
        .await?;

    Ok(runs.into_iter().map(|run| run.id).collect())
}

fn saved(rows: Vec<Row>) -> laravel::Result<Vec<Saved>> {
    let mut messages = Vec::with_capacity(rows.len());
    let mut latest_run = None;

    for row in rows {
        let message: Message = serde_json::from_str(&row.payload)?;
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
            user_id: meta.user_id,
            run_id: if message.role == Role::User {
                meta.run_id
            } else {
                latest_run
            },
            set_aside: row.status == SET_ASIDE,
            cut_short: row.status == CUT_SHORT,
            awaiting_approval: row.status == "awaiting_approval",
            trigger: meta.trigger.unwrap_or(Trigger::Message),
            exchange_id: meta.exchange_id,
            routine: meta.routine,
            forwarded: meta.forwarded.unwrap_or(false),
            picked: meta.picked,
            started: meta.started,
            edited: meta.edited,
            at: row.created_at,
            message,
        });
    }

    Ok(messages)
}

fn rows_of(nano: &Nano) -> db::Builder {
    db::table("agent_conversation_messages")
        .select(["id", "role", "status", "content", "payload", "meta", "created_at"])
        .filter(db::col("conversation_id").eq(nano.conversation_id.as_str()))
        // The chat says where it left out what a routine did, but nobody hears of any other quiet run...
        .filter(db::raw!(
            "(json_extract(meta, '$.quiet') IS NULL OR json_extract(meta, '$.routine') IS NOT NULL)"
        ))
}

/// The last of these, oldest first.
async fn newest(rows: db::Builder, limit: u64) -> laravel::Result<Vec<Row>> {
    let mut rows = rows.order_by(db::col("id").desc()).limit(limit).get::<Row>().await?;
    rows.reverse();

    Ok(rows)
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

/// Leave out what these entries say that's only for whoever they were for. Only once all of them are
/// there, because it depends on how each call ended.
fn for_viewer(entries: Vec<Entry>, of_others: &HashMap<usize, String>) -> Vec<Entry> {
    entries
        .into_iter()
        .enumerate()
        .map(|(index, entry)| match (entry, of_others.get(&index)) {
            (Entry::Used(used), Some(person)) => Entry::Used(used.for_others(Some(person))),
            (entry, _) => entry,
        })
        .collect()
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

/// Write down that a call in the latest step begins to run.
pub async fn started(nano: &Nano, call_id: &str) -> laravel::Result<()> {
    let conversation_id = nano.conversation_id.as_str();

    db::query!(
        "UPDATE agent_conversation_messages
        SET meta = json_insert(COALESCE(meta, '{{}}'), '$.started[#]', {call_id})
        WHERE id = (
            SELECT MAX(id) FROM agent_conversation_messages
            WHERE conversation_id = {conversation_id} AND role = 'assistant'
        )"
    )
    .update()
    .await?;

    Ok(())
}

/// Write down what a call is about to run with instead, or nothing would say so if its step is cut off. Call it
/// before `started`.
pub async fn edited(nano: &Nano, call_id: &str, arguments: &Value) -> laravel::Result<()> {
    let conversation_id = nano.conversation_id.as_str();
    let edited = json!({ "call": call_id, "arguments": arguments }).to_string();

    db::query!(
        "UPDATE agent_conversation_messages
        SET meta = json_insert(COALESCE(meta, '{{}}'), '$.edited[#]', json({edited}))
        WHERE id = (
            SELECT MAX(id) FROM agent_conversation_messages
            WHERE conversation_id = {conversation_id} AND role = 'assistant'
        )"
    )
    .update()
    .await?;

    Ok(())
}

/// The exchange a nano started with `ask_nano` or `tell_nano`.
fn exchange_in(result: &ToolResult) -> Option<u64> {
    if !matches!(result.name.as_str(), "ask_nano" | "tell_nano") {
        return None;
    }

    match &result.output {
        ToolOutput::Json(value) => value["exchange"].as_u64(),
        _ => None,
    }
}

/// The same for a call that its owner changed. The nano still has to hear what may have gone out.
fn interrupted_after_edit(call: ToolCall, arguments: &Value) -> ToolResult {
    let mut result = interrupted(call);

    if let ToolOutput::Text(said) = &mut result.output {
        said.push_str(
            " Your owner changed the call before they said yes, so it went by this and not by what you wrote: ",
        );
        said.push_str(&arguments.to_string());
    }

    result.arguments.clone_from(arguments);

    result
}

pub fn declined(call: ToolCall) -> ToolResult {
    ToolResult {
        output: ToolOutput::text("This was never answered, so it never ran."),
        failed: false,
        denied: true,
        ..interrupted(call)
    }
}

/// The chat's `wasStopped` in `resources/js/lib/tools.ts` goes by how this starts.
pub fn interrupted(call: ToolCall) -> ToolResult {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn why_there_is_no_picture_is_only_for_whoever_pays() {
        let limit = "You reached your spending limit of $20.00 for this month.";

        for (tool, told) in [("make_picture", "That didn't work."), ("read_file", limit)] {
            let mut output = ToolOutput::text(limit);
            keep_private(tool, true, &mut output);
            assert_eq!(output, ToolOutput::text(told));
        }
    }
}
