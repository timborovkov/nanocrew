use std::collections::BTreeMap;

use laravel::db::{self, Json};
use laravel::model::{BelongsTo, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::ai::summary::Summary;

use super::{CodingAgent, GithubEvent, Nano, OnBehalf, Reply, Room, User};

/// One piece of work for a nano, from the message that asked for it to the final reply.
use crate::services::approvals::Declared;
use crate::services::mcp::forms::{Answers, Inquiry};
use crate::services::sandbox::PageMark;

#[model]
pub struct Run {
    pub id: u64,
    pub nano_id: u64,
    /// Who the nano works for in this run. See `Person`.
    pub user_id: u64,
    pub trigger: Trigger,
    pub status: RunStatus,
    pub prompt: String,
    /// Whether the prompt reached the conversation, so a restarted run doesn't repeat it.
    pub prompt_saved: bool,
    /// The owner's answer to the tool calls this run is waiting on.
    pub approved: Option<bool>,
    /// What the owner is asked about those calls, and what was decided without them.
    #[serde(skip)]
    pub review: Option<Json<Vec<Reviewed>>>,
    /// The message whose calls wait for the owner, until their answer is acted on.
    pub waits_in: Option<u64>,
    /// Whether the owner took control of the browser since those calls were asked about.
    #[default]
    pub browser_taken: bool,
    /// Whether an earlier run may take this message in while it works.
    #[default]
    pub steers: bool,
    /// Where the message is in the conversation, once an earlier run has taken it in.
    pub message_id: Option<u64>,
    /// The run that did.
    pub joined: Option<u64>,
    /// The owner said stop, but the run hasn't ended yet. A restart shouldn't pick it up again.
    #[default]
    pub stopping: bool,
    /// Shared by everything one request from the owner sets off, so a stop can end all of it.
    #[default]
    pub chain: String,
    /// How many nanos the request passed through before this one.
    #[default]
    pub depth: u32,
    /// The chat it happens in. See `chat` and `conversation`.
    #[embed(prefix = "")]
    #[serde(skip)]
    pub room: Room,
    /// The nano's subagent that does this, or None for the nano itself.
    pub subagent_id: Option<u64>,
    /// The `PageGuest` who wrote to the nano, or None for everyone else. It's in a conversation of theirs, and
    /// the run is for whoever invited them. See `actions::guest_chats`.
    pub guest_id: Option<u64>,
    /// The message in the group that asked for it.
    pub group_message_id: Option<u64>,
    /// Whether the nano may answer that it has nothing to say: it can leave a group's message to the others,
    /// more reports are coming, or nobody asked for this run of a routine.
    #[default]
    pub may_pass: bool,
    /// It was a routine's and there was nothing to report, or the nano looked back and learned nothing.
    #[default]
    pub quiet: bool,
    /// The other nano's request this works on.
    pub exchange_id: Option<u64>,
    /// The nano's own request whose answer this brings.
    pub answer_to: Option<u64>,
    /// It brought words from outside that the conversation doesn't show: its message was passed on by
    /// something that had read some, or the nano was shown an unchecked memory, routine or skill. For a
    /// routine's run it's all it read, because its calls don't stay in sight.
    #[default]
    pub outside: bool,
    /// The messages this one answers. In a group, the `GroupMessage` has them.
    #[default]
    pub replies: Json<Vec<Reply>>,
    /// The nano's question whose option they clicked to send this, and what that option says. The nano wrote both,
    /// so they're never in `prompt`.
    pub question_id: Option<u64>,
    pub picked: Option<String>,
    /// How long the nano worked on it. Waiting for an answer doesn't count.
    #[default]
    pub worked_ms: u64,
    /// Only because it could see something that did, and may repeat it.
    #[default]
    pub repeats_outside: bool,
    /// When those words were first read, if that wasn't in this run. See `marks`.
    pub outside_at: Option<Timestamp>,
    /// The owner passed on a message that someone else wrote.
    #[default]
    pub forwarded: bool,
    /// They said it in a voice chat, and a model wrote it down.
    #[default]
    pub spoken: bool,
    /// What was said before it in that voice chat, if a voice model spoke for the nano, and what that made of it.
    pub talk: Option<String>,
    /// They wrote it in a group of a chat app, where others read the answer, or it goes on with that.
    #[default]
    pub among_others: bool,
    /// What someone had written there that it answers. That's a stranger's words.
    pub quoted: Option<String>,
    /// The artifact that wrote its message, until that's deleted. See `Trigger::Artifact`.
    pub page_id: Option<u64>,
    pub attempts: u32,
    /// How many records it changed or deleted that were there already. See `Standing::changed`.
    #[default]
    pub changed_records: u32,
    /// What its owner said yes to for as long as it works on this. Read it with `list_changes::covered`.
    #[serde(skip)]
    pub yes_to_lists: Option<Json<Vec<YesToList>>>,
    /// The login its owner gave it when it asked, so using that needs no yes for as long as it works on this.
    #[serde(skip)]
    pub given_login: Option<u64>,
    /// The routine it belongs to, and what that was called at the time.
    pub routine_id: Option<u64>,
    pub routine_name: Option<String>,
    /// Whether the nano wrote the instruction, and whether words from outside may have shaped that or
    /// the name, or someone else wrote them. See `Routine`.
    #[default]
    pub written_by_nano: bool,
    #[default]
    pub written_after_outside: bool,
    /// The nano its routine was set up for, if it wasn't its own idea or its owner's. If someone clicked an option,
    /// what the work that asked was held to.
    #[serde(skip)]
    pub on_behalf: Option<Json<OnBehalf>>,
    /// The start of what a webhook sent along, until the run ends. Strangers can write it.
    pub webhook_body: Option<String>,
    /// How much it sent. Only a run that a webhook started has this.
    pub webhook_bytes: Option<u64>,
    /// Whether that was more than `webhook_body` holds.
    #[default]
    pub webhook_cut: bool,
    /// What happened on GitHub, when it was GitHub that sent it.
    pub github_event: Option<GithubEvent>,
    /// What its routine's check came to, before any model was asked. See `routine_checks`.
    pub checked: Option<CheckResult>,
    /// What that said, until the run ends. If it didn't work, that stays. Strangers can write it.
    #[serde(skip)]
    pub check_said: Option<String>,
    /// Whether its routine waits for something that happens once.
    pub wait: Option<Wait>,
    /// Whether its routine was due, instead of the owner or a webhook starting it. And if so, whether
    /// a run of a routine had set that time.
    #[default]
    pub on_schedule: bool,
    #[default]
    pub planned_by_run: bool,
    /// Since when it's been waiting for an answer.
    pub waiting_since: Option<Timestamp>,
    /// Nobody answered in time.
    #[default]
    pub expired: bool,
    /// Why it failed. On a completed run, something its owner should know besides the answer.
    pub error: Option<String>,
    /// It went round in circles or was cut off, so there may be work left.
    #[default]
    pub reached_limit: bool,
    /// What its owner should know about a limit on work between nanos that it ran into.
    pub limit_note: Option<String>,
    /// What stands in for all messages of its conversation up to `summary_until`, once it got long. Only for
    /// the run's person, because it can say what others may not see.
    #[serde(skip)]
    pub summary: Option<Json<Summary>>,
    #[serde(skip)]
    pub summary_until: Option<u64>,
    /// How many searches and pages this run asked a service for that costs money.
    #[default]
    pub paid_lookups: u32,
    /// How many pictures it asked a model for.
    #[default]
    pub paid_pictures: u32,
    /// When it ended with something for its person that no message says: it failed, or left a question, a page or
    /// a picture without a word. See `actions::chat_reads`.
    pub news_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to]
    pub nano: BelongsTo<Nano>,
    #[belongs_to]
    pub user: BelongsTo<User>,
}

impl Run {
    /// The runs that haven't ended yet. The condition is that of the index `unfinished_runs`, word for word, or
    /// SQLite goes through every run there ever was.
    pub fn unfinished() -> db::Builder<Self> {
        Self::query().filter(db::raw!("runs.status IN ('queued', 'running', 'waiting')"))
    }

    /// Whether all it waits for is that its owner uses the nano's browser, or gives it a login.
    pub fn only_wants_takeover(&self) -> bool {
        let mut asked = self
            .review
            .iter()
            .flat_map(|items| items.iter())
            .filter(|item| matches!(item.finding, Finding::Asked(_)))
            .peekable();

        asked.peek().is_some()
            && asked.all(|item| Declared::needs_their_hands(&item.tool) && !Declared::pays(&item.tool))
    }

    /// Whether it ends without asking a model, because its routine's check found nothing to do.
    pub fn is_skipped(&self) -> bool {
        self.checked == Some(CheckResult::Nothing) && self.may_pass
    }

    /// When the words from outside that it brought in were first read.
    pub fn outside_since(&self) -> Timestamp {
        self.outside_at.unwrap_or(self.created_at)
    }

    /// Whether it read them itself, instead of hearing them from another run.
    pub fn read_outside(&self) -> bool {
        self.outside && !self.repeats_outside && self.outside_at.is_none()
    }

    /// Whether its message is what the owner wrote. One they passed on is a stranger's.
    pub fn is_owners_words(&self) -> bool {
        self.trigger.is_owner() && !self.forwarded && self.picked.is_none()
    }

    /// Where people see it. What a subagent does shows in the chat it was started in.
    pub fn chat(&self) -> ChatId {
        self.guest_id
            .map_or_else(|| self.room.chat(self.nano_id), ChatId::Guest)
    }

    /// Whether the nano itself does it, for the people of its space: no subagent, and nothing for a guest.
    pub fn is_nanos_own(&self) -> bool {
        self.subagent_id.is_none() && self.guest_id.is_none()
    }

    /// The same, for all runs in a query.
    pub fn nanos_own() -> db::Condition {
        Self::subagent_id.is_null() & Self::guest_id.is_null()
    }

    /// Whether the nano itself does it in a chat of its own, its main one or another: no group, subagent or guest.
    pub fn is_in_own_chat(&self) -> bool {
        self.room.is_nanos() && self.is_nanos_own()
    }

    /// The same, for all runs in a query.
    pub fn in_own_chats() -> db::Condition {
        Self::room.is_nanos() & Self::nanos_own()
    }

    /// Where people see them, with what subagents do there. Filter by the nano too.
    pub fn in_room(room: Room) -> db::Condition {
        Self::room.eq(&room) & Self::guest_id.is_null()
    }

    /// The runs of one conversation of a nano. Filter by the nano too.
    pub fn in_conversation(chat: ChatId) -> db::Condition {
        match chat {
            ChatId::Nano(_) => Self::room.eq(&Room::MAIN) & Self::nanos_own(),
            ChatId::Side(id) => Self::room.eq(&Room::side(id)) & Self::nanos_own(),
            ChatId::Group(id) => Self::room.eq(&Room::group(id)) & Self::nanos_own(),
            ChatId::Subagent(id) => Self::subagent_id.eq(id),
            ChatId::Guest(id) => Self::guest_id.eq(id),
        }
    }

    /// Whose conversation it's in. Only what the nano does itself is in the chat's.
    pub fn conversation(&self) -> ChatId {
        self.subagent_id.map_or_else(|| self.chat(), ChatId::Subagent)
    }
}

/// What a routine's check came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum CheckResult {
    /// There's something to do.
    Found,
    Nothing,
    /// The check itself doesn't work, so nobody knows.
    Broken,
}

/// How long a routine waits for something that happens once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Wait {
    /// It goes on until this has happened.
    Open,
    /// The time for it is up, so this run is the last one.
    Late,
}

/// Where a run's words are: the nano's main chat, another one with it, its part in a group, one of its subagents, or
/// what it says to a guest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChatId {
    /// The main chat of this nano.
    Nano(u64),
    /// A `SideChat`.
    Side(u64),
    Group(u64),
    Subagent(u64),
    Guest(u64),
}

impl ChatId {
    /// The address of its page in the app. A subagent has none, because it shows in the chat that
    /// `Run::chat` gives.
    pub fn path(self) -> String {
        match self {
            Self::Nano(id) => format!("/nanos/{id}"),
            Self::Side(id) => format!("/chats/{id}"),
            Self::Group(id) => format!("/groups/{id}"),
            Self::Subagent(_) => "/".to_owned(),
            // For whoever invited them...
            Self::Guest(id) => format!("/guests/{id}"),
        }
    }
}

/// What asked for a run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    /// The owner wrote a message.
    Message,
    /// The server restarted partway through a run.
    Recovery,
    /// The owner wrote in a group.
    Group,
    /// Another nano named it in a group.
    Mention,
    /// Someone's linked address sent a mail. It's proven to be from there, but it can hold anyone's words.
    Mail,
    /// Someone else sent a mail to the nano's own address. See `KeptMail`.
    Inbox,
    /// Someone's linked number sent a text message, or someone who made it look like that.
    Sms,
    /// Someone sent what an HTML artifact had put together. They saw it and pressed Send, but the artifact wrote it.
    Artifact,
    /// A guest from outside the space wrote to the nano about the one artifact they have. It's in a conversation
    /// of its own, where the nano has nothing but that artifact. See `actions::guest_chats`.
    Guest,
    /// Another nano asked for something.
    Request,
    /// Another nano answered.
    Answer,
    /// One of the nano's routines. Nobody may be watching.
    Routine,
    /// The nano gave one of its subagents something to do.
    Subagent,
    /// Subagents have ended, and the nano reads what came of it.
    Report,
    /// The nano goes on with what it keeps at. See `Goal`.
    Goal,
    /// A meeting it was in is over. See `Meeting`.
    Meeting,
    /// A phone call it made is over. See `PhoneCall`.
    Call,
    /// A command it ended its turn for is over. See `AwaitedCommand`.
    Command,
    /// The chat went quiet, and the nano looks back at what it can learn. See `actions::learning`.
    Learning,
    /// The chat went quiet, and the nano reports what it worked on there. See `actions::work_history`.
    WorkReport,
}

impl Trigger {
    /// What someone sent to a nano's own chat, from wherever that was.
    pub const WRITTEN: [Self; 4] = [Self::Message, Self::Mail, Self::Sms, Self::Artifact];

    /// What others only get to know the end of. What was said there is just for the run's person, and so is
    /// the file it's in.
    pub const PRIVATE: [Self; 2] = [Self::Meeting, Self::Call];

    /// What a nano does by itself once a chat is quiet, in this order. See `actions::quiet_chats`.
    pub const LOOKS_BACK: [Self; 2] = [Self::WorkReport, Self::Learning];

    pub fn looks_back(self) -> bool {
        Self::LOOKS_BACK.contains(&self)
    }

    pub fn is_private(self) -> bool {
        Self::PRIVATE.contains(&self)
    }

    /// Whether it came some way that doesn't prove who wrote it as well as signing in here does.
    pub const fn is_unproven(self) -> bool {
        matches!(self, Self::Mail | Self::Inbox | Self::Sms)
    }

    /// Whether the owner wrote the message themselves. Only their own words count when a model
    /// judges what a nano does.
    pub fn is_owner(self) -> bool {
        match self {
            Self::Message | Self::Group => true,
            Self::Recovery
            | Self::Mail
            | Self::Inbox
            | Self::Sms
            | Self::Artifact
            | Self::Guest
            | Self::Mention
            | Self::Request
            | Self::Answer
            | Self::Routine
            | Self::Subagent
            | Self::Report
            | Self::Goal
            | Self::Meeting
            | Self::Call
            | Self::Command
            | Self::Learning
            | Self::WorkReport => false,
        }
    }

    /// Whether the message always holds words from outside, such as whatever a webhook sent. When it
    /// depends on who sent it, say so with `marks::give` instead.
    pub fn brings_outside(self) -> bool {
        match self {
            Self::Mail
            | Self::Inbox
            | Self::Sms
            | Self::Artifact
            | Self::Guest
            | Self::Meeting
            | Self::Call
            | Self::Command => true,
            Self::Message
            | Self::Recovery
            | Self::Group
            | Self::Mention
            | Self::Request
            | Self::Answer
            | Self::Routine
            | Self::Subagent
            | Self::Report
            | Self::Goal
            | Self::Learning
            | Self::WorkReport => false,
        }
    }
}

/// A tool call that was checked before it ran.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Reviewed {
    pub call: String,
    pub tool: String,
    pub arguments: Value,
    pub finding: Finding,
    /// The memory entry it changes, as the nano saw it.
    pub entry: Option<Entry>,
    /// Which version of which server's tool it is, for a connected one.
    #[serde(default)]
    pub version: Option<String>,
    /// The page it's about, for a call that uses the one that's open.
    #[serde(default)]
    pub page: Option<PageMark>,
    /// The skill it changes, as the nano saw it.
    #[serde(default)]
    pub skill: Option<SkillBefore>,
    /// What it would do to a list.
    #[serde(default)]
    pub list: Option<ListChange>,
    /// What it would do to another nano.
    #[serde(default)]
    pub nano: Option<NanoChange>,
    /// Where it would have a coding agent work.
    #[serde(default)]
    pub workplace: Option<AskedWorkplace>,
    /// The computer of its owner's own that it would run a command on.
    #[serde(default)]
    pub computer: Option<AskedComputer>,
    /// The texts its owner wrote in place of the nano's, by the argument each is in. See `edited_calls`.
    #[serde(default)]
    pub edited: BTreeMap<String, String>,
    /// What it would pay, and on which page.
    #[serde(default)]
    pub payment: Option<AskedPayment>,
    /// The mail it would send.
    #[serde(default)]
    pub mail: Option<AskedMail>,
    /// What its server wants to know before it goes on with it.
    #[serde(default)]
    pub inquiry: Option<Inquiry>,
    /// What its owner answered to that, until the call uses it.
    #[serde(default)]
    pub answers: Option<Answers>,
}

/// A payment, as its owner saw it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskedPayment {
    pub card: u64,
    pub name: String,
    pub brand: String,
    pub last_four: String,
    /// Stands for what's saved in the card, so a yes doesn't count for another number.
    pub version: String,
    /// Where the page is, such as `https://shop.example`.
    pub site: String,
    pub title: String,
    /// The last lines of the page with an amount in them, and how many there are before those.
    pub amounts: Vec<String>,
    pub more_amounts: usize,
    /// Stands for the whole page.
    pub page: String,
}

/// A mail to people outside, as its owner saw it. Its text is in the call.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskedMail {
    pub to: Vec<String>,
    pub cc: Vec<String>,
    pub subject: String,
    pub files: Vec<AskedFile>,
}

/// A file that would go along with it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskedFile {
    pub path: String,
    /// What it's called in the mail.
    pub name: String,
    pub size: u64,
    /// Stands for what's in it, so a yes doesn't count for anything else.
    pub digest: String,
}

/// Where a coding agent would work, as its owner saw it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskedWorkplace {
    /// Cards from before there were others have none, and mean Claude Code.
    #[serde(default)]
    pub agent: CodingAgent,
    pub repository: String,
    pub branch: Option<String>,
    /// What the nano called the session, for one it goes on in.
    pub session: Option<String>,
}

/// A computer of someone's own, as they saw it. A yes to a command is only for the one with this key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskedComputer {
    pub name: String,
    pub system: String,
    pub runs_as: String,
    pub key: String,
}

/// What a call would do to another nano, as it's shown to whoever says yes to it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NanoChange {
    /// Empty for a new one.
    pub nano: Option<u64>,
    /// What it's called before the change.
    pub name: String,
    pub parts: Vec<NanoPart>,
    /// Why its owner has to answer for this themselves, even on Auto.
    pub for_owner: Option<String>,
}

/// One part of a nano that would change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NanoPart {
    pub what: PartName,
    /// Empty for a new nano.
    pub before: Option<String>,
    pub after: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PartName {
    Name,
    Role,
    Instructions,
    Introduction,
    Color,
    Picture,
    Model,
    /// How much it thinks.
    Effort,
}

impl PartName {
    pub fn is_text(self) -> bool {
        matches!(self, Self::Name | Self::Role | Self::Instructions | Self::Introduction)
    }
}

/// What a call would do to a list, in words. Much of it may be a stranger's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListChange {
    pub title: String,
    /// Which records, and what those say now. Empty if the call says it all.
    pub what: String,
    /// What else a yes covers, if it covers more than this call.
    pub covers: Option<String>,
    pub list: u64,
    /// The names of the list's fields by their ids, as whoever said yes saw them.
    #[serde(default)]
    pub fields: BTreeMap<String, String>,
    /// Whether something from outside was in sight, or in the records.
    pub outside: bool,
}

/// Its owner lets a run go on with one kind of change to one list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct YesToList {
    pub tool: String,
    pub list: u64,
    /// Whether they said it with something from outside in sight. Otherwise it ends once there is.
    pub outside: bool,
    /// How many messages the run had taken in by then.
    pub joined: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", content = "reason", rename_all = "snake_case")]
pub enum Finding {
    /// The rules let it through without a check, for as long as they do.
    Allowed,
    /// The checking model said yes.
    Passed,
    Refused(String),
    /// The owner decides, with a reason if there's more to say than that.
    Asked(Option<String>),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub id: u64,
    pub text: String,
    pub shared: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillBefore {
    pub name: String,
    pub description: String,
    pub steps: String,
    /// Whether all of its owner's nanos have it.
    pub shared: bool,
    /// The other nanos that have it, when it's only for some.
    #[serde(default)]
    pub also: Vec<String>,
    pub fingerprint: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Queued,
    Running,
    /// Paused until the owner answers an approval request.
    Waiting,
    /// Taken in by an earlier run, which answers it.
    Steered,
    Completed,
    /// The nano hasn't read its message if `prompt_saved` is still false.
    Failed,
    /// Ended by the owner. The same goes for its message.
    Stopped,
}
