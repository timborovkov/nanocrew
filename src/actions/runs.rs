use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use laravel::ai::{Agent, Decisions, Event, FinishReason, ForUser, PendingPrompt, StoppedBy, Stream};
use laravel::db::{self, Json};
use laravel::http::UploadedFile;
use laravel::model::{create, update};
use laravel::task;
use laravel::time::Timestamp;
use laravel::validation::invalid;
use tokio::time::Instant;

use crate::actions::approvals::{self, Gate, Settled, Sight};
use crate::actions::begun;
use crate::actions::delegation::Aftermath;
use crate::actions::deliveries::{self, Delivery, meta};
use crate::actions::edited_calls::{self, Edit};
use crate::actions::history;
use crate::actions::kit::{Computer, Kit};
use crate::actions::notices;
use crate::actions::replies::Written;
use crate::actions::routine_runs;
use crate::actions::spaces;
use crate::actions::steering;
use crate::actions::transcripts::{Draft, Transcript};
use crate::actions::tries::{Next, Tries, With};
use crate::actions::waiting::{self, Step};
use crate::actions::{
    awaited_commands, chat_reads, coding_sessions, computers, connections, delegation, goals, groups, guest_chats,
    message_queue, own_commands, pull_requests, questions, quiet_chats, routine_checks, side_chats, subagents,
    unread_tools, uploads,
};
use crate::ai::memory::Shown;
use crate::ai::nano_agent::ANSWER_TIME;
use crate::ai::repeats::Repeats;
use crate::ai::room::TooLong;
use crate::ai::summary::Summarizer;
use crate::ai::thinking::Thinking;
use crate::ai::{ChosenModel, Connections, NanoAgent, RunFailure};
use crate::models::{
    ChatId, Group, Nano, Page, Pause, Person, Purpose, Reply, Reviewed, Room, Run, RunStatus, Trigger, User, Wait,
};
use crate::services::approvals::{Declared, Versions};
use crate::services::feed::Feed;
use crate::services::mcp::forms::Filled;
use crate::services::runner::{Progress, Runner};
use crate::services::sandbox::{Halt, Sandbox};

const DRAFT_INTERVAL: Duration = Duration::from_millis(60);

const INTERRUPTED: &str = "The server restarted while you were working. Check what you had finished, then carry on.";

/// What a nano hears when its answer ended in the middle, because the connection to its model did.
const BROKE_OFF: &str = "Your last answer broke off before you were finished, and only its beginning arrived. Carry on \
    from there. If it was a message to someone, write all of it again.";

/// What a nano hears once its model turned the pictures of pages and files down.
const NO_PICTURES: &str = "Your model can't take the pictures of what you just read, so you don't see any. Carry on \
    with the text, and say so if something you need is only in a picture. Never guess what one shows.";
/// How that began in every version, because chats keep it.
const NO_PICTURES_START: &str = "Your model can't take the pictures of ";

/// What people read in the chat instead of a note that has a nano go on.
pub fn why_it_went_on(note: &str) -> &'static str {
    match note {
        BROKE_OFF => "The connection to its model broke off, so it went on from there.",
        _ if note.starts_with(NO_PICTURES_START) => "Its model can’t take these pictures, so it went on without them.",
        _ => "The server restarted, so it picked up where it left off.",
    }
}

/// What a nano hears when a routine's question has waited too long.
const NOBODY_ANSWERED: &str = "Nobody answered within 30 minutes, so this wasn't done. Don't ask again now. Say in \
    your reply that it wasn't done because nobody approved it in time.";

/// How long a run has to work before being cut off doesn't count against it. One that takes the server
/// down each time never gets that far.
const HOLDS_UP: Duration = Duration::from_mins(10);

/// What the owner sees when a nano went round in circles and didn't say how far it got either.
const NO_ANSWER_AT_LIMIT: &str = "It got stuck doing the same thing over and over, and didn’t say what is done and \
    what isn’t. Write “go on” to let it carry on.";

/// The same when it did say something, but wasn't done with that.
const CUT_OFF_AT_LIMIT: &str = "Its answer was cut off before it was finished. Write “go on” to let it carry on.";

/// Goes with its answer too, because only the owner can do something about this.
const BLOCKED_TO_THE_LIMIT: &str = "Most of what it tried wasn't allowed, so it got stuck. Your rules are in Settings, under Approvals. Write “go on” to let it carry on.";

/// What a run did and thought since it started or its owner last answered.
pub struct SoFar {
    thinking: Thinking,
    repeats: Repeats,
    /// When the model was last asked.
    asked: Option<Instant>,
    steps: usize,
    /// How many of them the model got to the end of.
    pub(super) finished: usize,
    /// What the last answer said before it broke off, which was saved.
    cut_off: Option<String>,
    calls: usize,
    refused: usize,
    began: Instant,
    has_held_up: bool,
}

impl SoFar {
    fn new(kit: &Kit) -> Self {
        Self {
            thinking: kit.thinking.clone(),
            repeats: kit.repeats.clone(),
            asked: None,
            steps: 0,
            finished: 0,
            cut_off: None,
            calls: 0,
            refused: 0,
            began: Instant::now(),
            has_held_up: false,
        }
    }

    /// A run that works for days is cut off by every update of the server, and each time it goes on.
    async fn held_up(&mut self, run: &Run) -> laravel::Result<()> {
        if self.has_held_up || self.began.elapsed() < HOLDS_UP {
            return Ok(());
        }

        self.has_held_up = true;
        Run::query().filter(Run::id.eq(run.id)).update().attempts(0_u32).await?;

        Ok(())
    }

    /// What comes of a run that went round in circles.
    fn reached_limit(&self, last: LastTurn) -> Outcome {
        let (said, problem) = match last {
            LastTurn::Answered(said) => (said, None),
            LastTurn::CutOff(said) => (said, Some(CUT_OFF_AT_LIMIT)),
            LastTurn::Silent => (String::new(), Some(NO_ANSWER_AT_LIMIT)),
        };
        let is_blocked = self.refused * 2 > self.calls;
        let note = if is_blocked {
            Some(BLOCKED_TO_THE_LIMIT)
        } else {
            problem
        };

        Outcome::ReachedLimit {
            answered: problem.is_none(),
            ending: Ending {
                said,
                note: note.map(ToOwned::to_owned),
                is_blocked,
                may_pass: None,
            },
        }
    }
}

/// How the last turn of a run went.
enum LastTurn {
    Answered(String),
    CutOff(String),
    Silent,
}

impl LastTurn {
    /// One without an end, which may have said something before.
    fn unfinished(said: String) -> Self {
        if said.trim().is_empty() {
            Self::Silent
        } else {
            Self::CutOff(said)
        }
    }
}

/// Where a run belongs: the chat it's in, and the request it came from. It begins with `in_room`, so nobody forgets to
/// say which chat that is.
pub struct Place {
    pub room: Room,
    /// Left empty for a new request from the owner.
    pub chain: String,
    pub depth: u32,
    pub group_message_id: Option<u64>,
    /// The nano's subagent that it's for.
    pub subagent_id: Option<u64>,
    /// The guest who asked for it.
    pub guest_id: Option<u64>,
    pub may_pass: bool,
    pub exchange_id: Option<u64>,
    pub answer_to: Option<u64>,
}

impl Place {
    pub fn in_room(room: Room) -> Self {
        Self {
            room,
            chain: String::new(),
            depth: 0,
            group_message_id: None,
            subagent_id: None,
            guest_id: None,
            may_pass: false,
            exchange_id: None,
            answer_to: None,
        }
    }
}

/// What a run leaves behind when it's over.
#[derive(Default)]
pub struct Ending {
    /// The last thing the nano said.
    pub said: String,
    /// For its owner: why it failed, or what they should know about the answer.
    pub note: Option<String>,
    /// Whether most of what it tried wasn't allowed.
    pub is_blocked: bool,
    /// Whether what made it fail may be over by itself after a while. None if nobody knows.
    pub may_pass: Option<bool>,
}

impl Ending {
    fn failed(reason: impl Into<String>) -> Self {
        Self {
            note: Some(reason.into()),
            ..Self::default()
        }
    }
}

enum Outcome {
    /// With the last thing it said.
    Finished(String),
    /// It went round in circles, and may have answered on its last turn.
    ReachedLimit {
        answered: bool,
        ending: Ending,
    },
    NeedsApproval,
    /// It didn't get to its model, for this reason.
    Broken(String),
}

/// The owner's answer to a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Once,
    /// Go on with the same kind of change to the same list for as long as this run works.
    ForRequest,
    /// Save a rule too, so nothing like it is asked again.
    Always,
    /// They gave it the login it asked for, which is saved by now.
    Login(u64),
    /// A yes to one payment, which has a form of its own.
    Payment,
    No,
}

impl From<bool> for Answer {
    fn from(approve: bool) -> Self {
        if approve { Self::Once } else { Self::No }
    }
}

/// Queue work for a nano and start on it right away if it's free. The run uses this person's accounts
/// and rules, and only they can answer what it asks. It's in the nano's main chat, like all that comes from elsewhere.
pub async fn enqueue(nano: &Nano, person: impl Into<Person>, trigger: Trigger, prompt: &str) -> laravel::Result<Run> {
    enqueue_with_files(nano, person, trigger, prompt, &[]).await
}

/// `enqueue`, for a message that something else passes on. The person is whoever that work was for,
/// which a nano's tool gets from `Gate::person`.
///
/// `outside` says whether whoever wrote it had taken in outside content, so the mark follows the words.
/// A nano's tool gets it from `Gate::has_outside`, and anything else from
/// `approvals::has_outside_content`. Between nanos, `marks` does this.
pub async fn enqueue_carrying(
    nano: &Nano,
    person: impl Into<Person>,
    trigger: Trigger,
    prompt: &str,
    outside: bool,
) -> laravel::Result<Run> {
    let mut work = Work::new(Room::MAIN, person, trigger, prompt);
    work.seen.outside = outside;

    queue(nano, &work, &[]).await
}

pub async fn enqueue_with_files(
    nano: &Nano,
    person: impl Into<Person>,
    trigger: Trigger,
    prompt: &str,
    files: &[UploadedFile],
) -> laravel::Result<Run> {
    queue(nano, &Work::new(Room::MAIN, person, trigger, prompt), files).await
}

/// `enqueue`, for what someone said in a voice chat.
pub async fn enqueue_spoken(nano: &Nano, person: impl Into<Person>, prompt: &str) -> laravel::Result<Run> {
    let work = Work {
        spoken: true,
        ..Work::new(Room::MAIN, person, Trigger::Message, prompt)
    };

    queue(nano, &work, &[]).await
}

/// `enqueue_spoken`, for what a voice model handed over. `talk` is what was said before, and may hold a stranger's
/// words if the voice model has seen any.
pub async fn enqueue_talked(
    nano: &Nano,
    person: impl Into<Person>,
    prompt: &str,
    talk: &str,
    outside: bool,
) -> laravel::Result<Run> {
    let mut work = Work {
        spoken: true,
        talk: (!talk.is_empty()).then_some(talk),
        ..Work::new(Room::MAIN, person, Trigger::Message, prompt)
    };
    work.seen.outside = outside && work.talk.is_some();

    queue(nano, &work, &[]).await
}

/// `enqueue`, for what an HTML artifact wrote and someone sent. Whatever the artifact has in it can be a
/// stranger's, so none of it counts as that person's words.
pub async fn enqueue_from_artifact(
    nano: &Nano,
    person: impl Into<Person>,
    page: &Page,
    prompt: &str,
) -> laravel::Result<Run> {
    let mut work = Work {
        page_id: Some(page.id),
        ..Work::new(Room::MAIN, person, Trigger::Artifact, prompt)
    };
    work.seen.outside = true;

    queue(nano, &work, &[]).await
}

/// `enqueue_with_files`, for someone's message that answers earlier ones in the chat. If one of those
/// may hold a stranger's words, so does the quote of it. With `keeps_at` the nano goes on until
/// it's done.
pub async fn enqueue_reply(
    nano: &Nano,
    room: Room,
    person: impl Into<Person>,
    written: &Written,
    files: &[UploadedFile],
    keeps_at: bool,
) -> laravel::Result<Run> {
    let person = person.into();
    let work = Work {
        seen: written.sight(nano, person).await?,
        replies: &written.replies,
        keeps_at,
        ..Work::new(room, person, Trigger::Message, &written.text)
    };

    queue(nano, &work, files).await
}

/// What a run is for.
pub struct Work<'a> {
    /// The chat it's in, which is never a group. Those have messages of their own.
    pub room: Room,
    pub person: Person,
    pub trigger: Trigger,
    pub prompt: &'a str,
    /// What was in sight of whoever wrote the prompt, so it may hold a stranger's words.
    pub seen: Sight,
    /// Whether the prompt is a message someone else wrote and the owner passed on.
    pub forwarded: bool,
    /// The messages it answers.
    pub replies: &'a [Reply],
    /// Whether the nano keeps at it until it's done.
    pub keeps_at: bool,
    /// Whether it was said in a voice chat, where the answer is read aloud.
    pub spoken: bool,
    /// What came before it in a talk with a voice model.
    pub talk: Option<&'a str>,
    /// Whether it was written in a group of a chat app, where others read the answer.
    pub among_others: bool,
    /// What someone else had written there that it answers.
    pub quoted: Option<&'a str>,
    /// The artifact that wrote it.
    pub page_id: Option<u64>,
    /// When they wrote it, if it waited before it was sent.
    pub written_at: Option<Timestamp>,
}

impl<'a> Work<'a> {
    pub fn new(room: Room, person: impl Into<Person>, trigger: Trigger, prompt: &'a str) -> Self {
        Self {
            room,
            person: person.into(),
            trigger,
            prompt,
            seen: Sight::default(),
            forwarded: false,
            replies: &[],
            keeps_at: false,
            spoken: false,
            talk: None,
            among_others: false,
            quoted: None,
            page_id: None,
            written_at: None,
        }
    }
}

/// Save work together with its files. Do it in a transaction, and call `start` once that's done.
pub async fn save(nano: &Nano, work: &Work<'_>, kept: &[uploads::Kept]) -> laravel::Result<Run> {
    let chat = work.room.chat(nano.id);

    // Before the run, or its message would count as one that came later...
    let goal = if work.keeps_at {
        Some(goals::set(nano, work.person, work.prompt).await?)
    } else {
        None
    };

    if Trigger::WRITTEN.contains(&work.trigger) {
        let written_at = work.written_at.unwrap_or_else(|| laravel::now().timestamp());
        questions::pass_over(chat, work.person, written_at).await?;
    }

    let mut run = add(nano, work.person, work.trigger, work.prompt, Place::in_room(work.room)).await?;
    side_chats::written(chat, work.prompt, kept).await?;

    update!(run {
        // Others would read the answer to whatever private work it joined...
        steers: run.steers && !work.among_others,
        outside: work.seen.outside || work.forwarded || work.quoted.is_some(),
        forwarded: work.forwarded,
        spoken: work.spoken,
        talk: work.talk.map(ToOwned::to_owned),
        among_others: work.among_others,
        quoted: work.quoted.map(ToOwned::to_owned),
        page_id: work.page_id,
        replies: work.replies.to_vec(),
    })
    .await?;

    if let Some(mut goal) = goal {
        update!(goal { asked_in: run.id }).await?;
    }

    uploads::attach(nano, &run, kept).await?;
    unread_tools::carry_over(&run, &work.seen.runs).await?;

    Ok(run)
}

async fn queue(nano: &Nano, work: &Work<'_>, files: &[UploadedFile]) -> laravel::Result<Run> {
    let kept = uploads::keep(nano.id, files).await?;
    let queued = db::transaction(async |_tx| on_heap(|| save(nano, work, &kept)).await).await;

    if queued.is_err() {
        uploads::discard(&kept).await;
    }

    let run = queued?;
    start(nano).await?;

    Ok(run)
}

/// Save a run without waking the nano. Call it in a transaction, and `start` after it.
///
/// The person is whoever began the piece of work, however many nanos it has passed through since. All
/// runs of one `chain` are for the same person.
pub async fn add(
    nano: &Nano,
    person: impl Into<Person>,
    trigger: Trigger,
    prompt: &str,
    place: Place,
) -> laravel::Result<Run> {
    let person = person.into();

    // It may have been archived since the caller loaded it...
    if Nano::find_or_fail(nano.id).await?.archived_at.is_some() {
        return Err(laravel::abort_with(409, "This nano is archived. Restore it first."));
    }

    // Or they may have left its space...
    laravel::abort_unless(spaces::role(person, nano.space_id).await?.is_some(), 404)?;

    let chain = if place.chain.is_empty() {
        laravel::str::uuid7().to_string()
    } else {
        place.chain
    };

    // Whatever it goes on with in its own chat is answered in the group it began in...
    let is_own =
        place.room.is_nanos() && place.subagent_id.is_none() && place.guest_id.is_none() && place.exchange_id.is_none();
    let among_others = is_own
        && Run::query()
            .filter(Run::nano_id.eq(nano.id))
            .filter(Run::chain.eq(chain.as_str()))
            .filter(Run::among_others.eq(true))
            .exists()
            .await?;

    // What it goes on with after a routine's run may be what that waits for...
    let waits = is_own && routine_runs::waits_behind(nano.id, &chain).await?.is_some();

    create!(Run {
        nano: nano,
        user_id: person.id(),
        wait: waits.then_some(Wait::Open),
        among_others: among_others,
        trigger: trigger,
        status: RunStatus::Queued,
        prompt: prompt,
        prompt_saved: false,
        steers: trigger == Trigger::Message && steering::allowed(nano, place.room.chat(nano.id)).await?,
        chain: chain.as_str(),
        depth: place.depth,
        room: place.room,
        group_message_id: place.group_message_id,
        subagent_id: place.subagent_id,
        guest_id: place.guest_id,
        may_pass: place.may_pass,
        exchange_id: place.exchange_id,
        answer_to: place.answer_to,
        expired: routine_runs::gave_up(&chain).await?,
        attempts: 0,
    })
    .await
}

/// Answer the approval a nano is waiting on, and let it carry on.
///
/// Returns false if those exact calls aren't waiting any more. What someone else is asked doesn't
/// exist for this person.
pub async fn answer(
    nano: &Nano,
    person: impl Into<Person>,
    message_id: u64,
    calls: &[String],
    answer: impl Into<Answer>,
) -> laravel::Result<bool> {
    let (person, answer) = (person.into(), answer.into());
    let answered = record_answer(nano, person, message_id, calls, answer).await?;

    if answered {
        go_on(nano, person, answer).await?;
    }

    Ok(answered)
}

/// The rest of `answer`, once what it saved is there.
pub async fn go_on(nano: &Nano, person: Person, answer: Answer) -> laravel::Result<()> {
    // Other pages show the rules too...
    if answer == Answer::Always {
        connections::tell(person).await?;
    }

    start(nano).await
}

/// The part of `answer` that belongs in a transaction. Call `go_on` once that's done.
pub async fn record_answer(
    nano: &Nano,
    person: Person,
    message_id: u64,
    calls: &[String],
    answer: Answer,
) -> laravel::Result<bool> {
    record_filled(nano, person, message_id, calls, answer, &[], None).await
}

/// The same, with what the owner made of the calls on the card, and a yes counts for exactly these texts. Also with
/// what they filled in where a server wants to know something first, by the call. None if they didn't see that, which
/// isn't the same as leaving it all empty.
pub async fn record_filled(
    nano: &Nano,
    person: Person,
    message_id: u64,
    calls: &[String],
    answer: Answer,
    edits: &[Edit],
    filled: Option<&[(String, Filled)]>,
) -> laravel::Result<bool> {
    db::transaction(async |_tx| {
        let waiting = Run::query()
            .filter(Run::nano_id.eq(nano.id))
            .filter(Run::status.eq(RunStatus::Waiting))
            // Some providers reuse the IDs of calls, so the message they're in has to match too...
            .filter(Run::waits_in.eq(message_id))
            .first()
            .await?;

        let Some(mut run) = waiting else {
            return Ok(false);
        };
        // It may have asked in a group...
        let Some(nano) = groups::present(nano, run.conversation()).await? else {
            return Ok(false);
        };
        let Some(step) = Step::load(&nano, message_id).await? else {
            return Ok(false);
        };

        laravel::abort_unless(Person::from(&run) == person, 404)?;

        let asked = approvals::questions(&nano, &run, step.pending()).await?;
        let same_calls = asked.len() == calls.len() && asked.iter().all(|question| calls.contains(&question.id));

        if !same_calls {
            return Ok(false);
        }

        // A rule or a yes to more like it would be about what the nano wrote...
        laravel::abort_unless(edits.is_empty() || answer == Answer::Once, 422)?;

        let mut review = run.review.take();
        let reviewed = review.as_mut().map(|items| items.0.as_mut_slice()).unwrap_or_default();

        if let Err(problem) = edited_calls::keep(reviewed, edits) {
            invalid!(edits => problem.why());
        }

        // Nothing but the card shows what the server asks, so a plain yes from anywhere else isn't one...
        if answer != Answer::No {
            answer_servers(reviewed, answer, filled)?;
        }

        if answer == Answer::Always {
            let Some(offer) = approvals::offer(&asked) else {
                return Err(laravel::abort_with(422, "This can only be allowed once."));
            };

            approvals::always_allow(person, offer).await?;
        }

        let is_payment = asked.iter().any(|question| Declared::pays(&question.tool));

        // Nothing else says yes to one, however someone got to it...
        if answer != Answer::No && is_payment != (answer == Answer::Payment) {
            return Err(laravel::abort_with(422, "Say yes to a payment on its card in the app."));
        }

        if let Answer::Login(id) = answer {
            laravel::abort_unless(approvals::is_wanted(&asked, id, person).await?, 422)?;
        }

        let mut yes_to_lists = run.yes_to_lists.take().map(|yes| yes.0).unwrap_or_default();

        match answer {
            Answer::ForRequest => {
                laravel::abort_unless(approvals::covers_request(&asked), 422)?;
                yes_to_lists.extend(approvals::yes_for_request(&run, &asked).await?);
            }
            // They think differently about it now...
            Answer::No => yes_to_lists.clear(),
            Answer::Once | Answer::Always | Answer::Login(_) | Answer::Payment => {}
        }

        let given_login = match answer {
            Answer::Login(id) => Some(id),
            Answer::No => None,
            Answer::Once | Answer::ForRequest | Answer::Always | Answer::Payment => run.given_login,
        };

        update!(run {
            status: RunStatus::Queued,
            review: review,
            yes_to_lists: Some(Json(yes_to_lists)),
            given_login: given_login,
            approved: Some(answer != Answer::No),
            stopping: false,
            expired: false,
            attempts: 0,
        })
        .await?;

        Ok(true)
    })
    .await
}

/// Keep what the owner answered to what servers want to know. It counts for these calls, once.
fn answer_servers(
    reviewed: &mut [Reviewed],
    answer: Answer,
    filled: Option<&[(String, Filled)]>,
) -> laravel::Result<()> {
    let was_seen = answer == Answer::Once && filled.is_some();
    let filled = filled.unwrap_or_default();
    let is_asked = |call: &String| reviewed.iter().any(|item| item.call == *call && item.inquiry.is_some());
    laravel::abort_unless(filled.iter().all(|(call, _)| is_asked(call)), 422)?;

    for item in reviewed.iter_mut() {
        let Some(inquiry) = &item.inquiry else { continue };
        let theirs: Vec<_> = filled
            .iter()
            .filter(|(call, _)| *call == item.call)
            .map(|(_, one)| one.clone())
            .collect();

        if !was_seen {
            return Err(laravel::abort_with(422, "Answer this on its card in the app."));
        }

        match inquiry.answer(&theirs) {
            Ok(answers) => item.answers = Some(answers),
            Err(problem) => invalid!(filled => problem.why()),
        }
    }

    Ok(())
}

/// A nano's runs that haven't ended yet, oldest first.
pub async fn unfinished(nano_ids: Vec<u64>) -> laravel::Result<Vec<Run>> {
    let mut runs = Run::unfinished().filter(Run::nano_id.is_in(nano_ids)).get().await?;
    // In SQL, this would have SQLite go through all of a nano's runs, because one index has them in that order...
    runs.sort_unstable_by_key(|run| run.id);

    Ok(runs)
}

/// The nano's latest run in one conversation, leaving out messages that joined an earlier one, and when it only
/// looked back. The conditions in SQL are those of the index `latest_runs`, word for word, or it isn't used.
pub async fn latest(nano: &Nano, chat: ChatId) -> laravel::Result<Option<Run>> {
    let runs = Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .filter(Run::in_conversation(chat))
        .filter(db::raw!(
            "status <> 'steered' AND trigger NOT IN ('learning', 'work_report')"
        ))
        // One that waited for an answer may have ended after newer ones...
        .order_by(Run::updated_at.desc())
        .order_by(Run::id.desc());

    runs.first().await
}

/// Stop what a nano is doing in one of its own chats, everything that set off, and everything this person asked
/// for there before now, answered or not. What others asked for and work that something else started keep
/// their place, and so does what that asks. So does all that goes on in its other chats.
///
/// Messages the nano hasn't read stay in the chat. It reads them when the owner writes again.
pub async fn stop(nano: &Nano, room: Room, person: impl Into<Person>) -> laravel::Result<()> {
    let aftermath = record_stop(nano, room, person.into(), None).await?;

    end_stopped(nano, aftermath).await
}

/// The part of `stop` that belongs in a transaction. Give what it returns to `end_stopped` once
/// that's done. The `spared` chain goes on, for a nano that stops another one while it works on that.
pub async fn record_stop(nano: &Nano, room: Room, person: Person, spared: Option<&str>) -> laravel::Result<Aftermath> {
    let chat = room.chat(nano.id);

    db::transaction(async |_tx| {
        // These may have joined a run that a restart put back in the queue...
        steering::let_go_of(nano, chat, person).await?;
        message_queue::pause(chat, Some(person), Pause::Stopped).await?;
        goals::stopped(nano, room, person).await?;
        let mut aftermath = awaited_commands::stopped(nano, room, person, spared).await?;
        aftermath.add(coding_sessions::stopped(nano, room, person, spared).await?);
        aftermath.add(own_commands::stopped(nano, room, person, spared).await?);

        for run in unfinished(vec![nano.id]).await? {
            let is_here = run.conversation() == chat;

            if is_here && Person::from(&run) == person && is_message(&run) && run.status != RunStatus::Running {
                waiting::close(nano, &run).await?;
            }
        }

        Run::query()
            .filter(Run::nano_id.eq(nano.id))
            .filter(Run::in_conversation(chat))
            .filter(Run::user_id.eq(person.id()))
            .filter(Run::status.is_in([RunStatus::Queued, RunStatus::Waiting]))
            .filter(Run::trigger.is_in(Trigger::WRITTEN))
            .update()
            .status(RunStatus::Stopped)
            .await?;

        // It may have asked another nano, and be waiting for the answer...
        let asked = delegation::open_for(nano, room, person).await?;
        let own = Run::unfinished()
            .filter(Run::nano_id.eq(nano.id))
            .filter(Run::in_room(room))
            .get()
            .await?;
        // An answer or a report carries on with what the owner asked for...
        let chains = own
            .into_iter()
            .filter(|run| match run.status {
                // Others' may go on, because they don't keep the nano busy...
                _ if run.subagent_id.is_some() => Person::from(run) == person,
                RunStatus::Running => true,
                _ if Person::from(run) != person => false,
                RunStatus::Waiting => asks_for_owner(run),
                _ => {
                    matches!(
                        run.trigger,
                        Trigger::Answer | Trigger::Report | Trigger::Goal | Trigger::Command
                    ) || run.trigger.looks_back()
                }
            })
            .map(|run| run.chain);

        let chains = chains.chain(asked.into_iter().map(|exchange| exchange.chain));

        let chains = chains.filter(|chain| spared != Some(chain.as_str())).collect();
        aftermath.add(delegation::stop(chains).await?);

        Ok(aftermath)
    })
    .await
}

pub async fn end_stopped(nano: &Nano, aftermath: Aftermath) -> laravel::Result<()> {
    aftermath.carry_out().await?;

    // Others may have been in line behind it...
    start(nano).await
}

/// Stop what a group's members are doing for it, everything this person asked for there, and everything
/// that set off. What waits or is queued for someone else keeps its place.
pub async fn stop_group(group: &Group, person: impl Into<Person>) -> laravel::Result<()> {
    let person = person.into();
    let aftermath = db::transaction(async |_tx| {
        message_queue::pause(ChatId::Group(group.id), Some(person), Pause::Stopped).await?;

        let mut chains: Vec<_> = groups::unfinished(group)
            .await?
            .into_iter()
            .filter(|run| Person::from(run) == person || run.status == RunStatus::Running && run.is_nanos_own())
            .map(|run| run.chain)
            .collect();

        for (_, nano) in groups::members(group).await? {
            let asked = delegation::open_for(&nano, Room::group(group.id), person).await?;
            chains.extend(asked.into_iter().map(|exchange| exchange.chain));
        }

        delegation::stop(chains).await
    })
    .await?;

    aftermath.carry_out().await?;
    laravel::resolve::<Feed>().await?.space_changed(group.space_id);

    Ok(())
}

/// Whether its person wrote to the nano alone, from wherever that was.
fn is_message(run: &Run) -> bool {
    Trigger::WRITTEN.contains(&run.trigger)
}

/// Whether a run waits with a question about what its owner asked for in one of the nano's own chats, so a stop
/// there ends it.
pub fn asks_for_owner(run: &Run) -> bool {
    run.status == RunStatus::Waiting
        && run.trigger != Trigger::Routine
        && run.is_in_own_chat()
        && run.exchange_id.is_none()
}

/// Messages in a chat whose run ended before the nano read them, oldest first. Without a model, for example,
/// a run fails before it gets that far.
pub async fn held(nano: &Nano, chat: ChatId) -> laravel::Result<Vec<Run>> {
    let mut held = Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .filter(Run::status.is_in([RunStatus::Stopped, RunStatus::Failed]))
        .filter(Run::trigger.is_in(Trigger::WRITTEN))
        .filter(Run::in_conversation(chat))
        .filter(Run::prompt_saved.eq(false))
        .get()
        .await?;
    // Not in SQL, for the same reason as in `unfinished`...
    held.sort_unstable_by_key(|run| run.id);

    Ok(held)
}

/// The ones this person wrote. Only their own work may take them in.
pub async fn held_for(nano: &Nano, chat: ChatId, person: impl Into<Person>) -> laravel::Result<Vec<Run>> {
    let person = person.into();
    let mut held = held(nano, chat).await?;
    held.retain(|run| Person::from(run) == person);

    Ok(held)
}

/// Queue a run that was cut off, or give up on it if it keeps happening. Whatever command it was on has
/// ended by now.
pub async fn recover(mut run: Run, retry: bool) -> laravel::Result<()> {
    let Some(nano) = Nano::find(run.nano_id).await? else {
        return Ok(());
    };

    if run.stopping {
        return finish(&run, &nano, RunStatus::Stopped, Ending::default()).await;
    }

    // It only had to be written down that it waits. An answer is still there if nothing was done with
    // it, so that one gets another try below...
    if run.waits_in.is_some() && !(retry && run.approved.is_some()) {
        // Without a time, a routine's would wait forever...
        let waiting_since = run.waiting_since.or_else(|| Some(laravel::now().timestamp()));

        return db::transaction(async |_tx| {
            update!(run {
                status: RunStatus::Waiting,
                approved: None,
                waiting_since,
            })
            .await?;

            // Nobody heard about it if the server died just before that...
            notices::asked(run.id, &nano).await
        })
        .await;
    }

    // Nobody waits for it, and the next look back covers the same...
    if run.trigger.looks_back() && run.waiting_since.is_none() {
        return finish(&run, &nano, RunStatus::Stopped, Ending::default()).await;
    }

    if retry {
        return db::transaction(async |_tx| {
            questions::drop_unseen(&run, &nano).await?;

            update!(run {
                status: RunStatus::Queued
            })
            .await
        })
        .await;
    }

    finish(
        &run,
        &nano,
        RunStatus::Failed,
        Ending {
            may_pass: Some(false),
            ..Ending::failed("This kept getting interrupted, so it was stopped.")
        },
    )
    .await
}

/// End a run for good. If its owner pressed Stop just before, that's how it ended.
async fn finish(run: &Run, nano: &Nano, status: RunStatus, ending: Ending) -> laravel::Result<()> {
    conclude(run, nano, status, ending).await?.carry_out().await
}

/// The part of `finish` that belongs in a transaction.
async fn conclude(run: &Run, nano: &Nano, status: RunStatus, ending: Ending) -> laravel::Result<Aftermath> {
    db::transaction(async |_tx| {
        if run.guest_id.is_some() {
            guest_chats::ended(run, nano, status, &ending).await?;

            return Ok(Aftermath::default());
        }

        let latest = Run::find(run.id).await?;
        let stopping = latest.as_ref().is_some_and(|run| run.stopping);

        if let Some(run) = &latest {
            waiting::close(nano, run).await?;
        }

        if status != RunStatus::Completed {
            questions::drop_unseen(run, nano).await?;
        }

        let status = if stopping && status != RunStatus::Completed {
            RunStatus::Stopped
        } else {
            status
        };
        // How a subagent ends is no answer to anyone the nano works for...
        let is_nanos = run.subagent_id.is_none();
        // Before looking for a limit, because this may be where it's reached...
        let mut aftermath = if is_nanos && status == RunStatus::Completed {
            groups::reply(run, nano, &ending.said, stopping).await?
        } else {
            Aftermath::default()
        };

        let limited = match &latest {
            Some(run) if ending.note.is_none() && status == RunStatus::Completed && run.subagent_id.is_none() => {
                delegation::limit_note(run).await?
            }
            _ => None,
        };
        let error = ending
            .note
            .as_deref()
            .or(limited.as_deref())
            .filter(|_| status != RunStatus::Stopped);

        let has_news = chat_reads::has_news(run, nano, status, &ending.said).await?;

        Run::query()
            .filter(Run::id.eq(run.id))
            .update()
            .status(status)
            .news_at(has_news.then(|| Timestamp::from(laravel::now())))
            .error(error.map(ToOwned::to_owned))
            .reached_limit(run.reached_limit)
            .await?;

        routine_runs::ended(run, status).await?;
        message_queue::ended(run, status).await?;

        if steering::takes_in(run) {
            if stopping || status == RunStatus::Stopped {
                steering::let_go(nano, run.conversation()).await?;
            } else {
                steering::release(nano, run.conversation()).await?;
            }
        }

        if let Some(run) = &latest {
            subagents::give_back(run).await?;
        }

        if is_nanos {
            if let Some(run) = &latest {
                aftermath.add(subagents::go_on(run, nano).await?);
            }

            aftermath.add(delegation::settle(run, nano, status, &ending).await?);
        } else {
            aftermath.add(subagents::ended(run, nano, status, &ending).await?);
        }

        if status == RunStatus::Completed && error.is_none() {
            routine_runs::settle_down(run, nano).await?;
        }

        quiet_chats::settle_down(run, nano).await?;

        let (news, next) = goals::run_ended(run, nano, status, &ending).await?;
        aftermath.add(next);

        // Last, because by now it's clear which messages this run has answered, and what it led to...
        notices::ended(run, nano, status, error, news).await?;

        Ok(aftermath)
    })
    .await
}

/// End what runs that are over were doing on the nano's computer. If nothing else of the nano is at
/// work, `is_alone`, that's everything there, and so it is if one run's commands can't be told apart or
/// ended by themselves. A Docker problem is only reported, so a run still ends.
pub async fn interrupt_commands(sandbox: &str, run_ids: &[u64], is_alone: bool, halt: Halt) {
    let interrupted = async {
        let computer = laravel::resolve::<Sandbox>().await?;

        if is_alone {
            return computer.interrupt(sandbox).await;
        }

        for run_id in run_ids {
            if let Err(error) = computer.interrupt_run(sandbox, *run_id, halt).await {
                laravel::report(error);

                // The others lose a command, but none goes on that its owner stopped...
                return computer.interrupt(sandbox).await;
            }
        }

        Ok(())
    };

    if let Err(error) = interrupted.await {
        laravel::report(error);
    }
}

/// Get a nano going on what's in its queue. Not in a transaction, because it can't see that yet.
pub async fn start(nano: &Nano) -> laravel::Result<()> {
    // In a task of its own, because ending a run goes deep, and so may whatever called this...
    task::spawn(quiet_chats::make_way(nano.clone())).await??;

    let runner = laravel::resolve::<Runner>().await?;

    laravel::resolve::<Feed>().await?.changed(nano);
    runner.wake(nano.id)?;
    // The nano may be busy with something long, which its subagents don't wait for...
    runner.wake_subagents(nano.id).await
}

/// Close the screen of a subagent whose work is over. A Docker problem is only reported, so its run still ends.
async fn close_desktop(nano: &Nano, subagent_id: u64) {
    let closed = async {
        laravel::resolve::<Sandbox>()
            .await?
            .close_desktop(&nano.sandbox, subagent_id)
            .await
    };

    if let Err(error) = closed.await {
        laravel::report(error);
    }
}

/// Do one claimed run. A failure is saved on the run rather than returned, so the next one starts.
pub async fn execute(mut run: Run, nano: Nano, progress: &Progress) -> laravel::Result<()> {
    // Whoever asked may have left since, and then nobody is there to work for...
    if spaces::role(&run, nano.space_id).await?.is_none() {
        finish(&run, &nano, RunStatus::Stopped, Ending::default()).await?;
        progress.changed();

        return Ok(());
    }

    let started = Instant::now();
    let outcome = task::select! {
        outcome = on_heap(|| work(&mut run, &nano, progress)) => Some(outcome),
        () = progress.stopped() => None,
    };

    // It may wait for hours now, or be over...
    if run.guest_id.is_none()
        && let Err(error) = laravel::resolve::<Sandbox>()
            .await?
            .end_recording_of(&nano.sandbox, run.id)
            .await
    {
        laravel::report(error);
    }

    let worked = u64::try_from(started.elapsed().as_millis())?;

    if let Some(id) = run.subagent_id {
        close_desktop(&nano, id).await;
    }

    Run::query()
        .filter(Run::id.eq(run.id))
        .update()
        .worked_ms(run.worked_ms + worked)
        .await?;

    match outcome {
        Some(Ok(Outcome::Finished(said))) => {
            let ending = Ending {
                said,
                ..Ending::default()
            };
            on_heap(|| finish(&run, &nano, RunStatus::Completed, ending)).await?;
        }
        Some(Ok(Outcome::ReachedLimit { answered, ending })) => {
            let status = if answered {
                RunStatus::Completed
            } else {
                RunStatus::Failed
            };
            run.reached_limit = true;
            on_heap(|| finish(&run, &nano, status, ending)).await?;
        }
        Some(Ok(Outcome::NeedsApproval)) => {
            let waiting = db::transaction(async |_tx| {
                let waiting = Run::query()
                    .filter(Run::id.eq(run.id))
                    .filter(Run::stopping.eq(false))
                    .update()
                    .status(RunStatus::Waiting)
                    .await?;

                if waiting > 0 {
                    notices::asked(run.id, &nano).await?;
                }

                Ok(waiting)
            })
            .await?;

            // Stopped a moment ago, so there's nothing left to ask...
            if waiting == 0 {
                progress.end_commands().await;
                on_heap(|| finish(&run, &nano, RunStatus::Stopped, Ending::default())).await?;
            }
        }
        Some(Ok(Outcome::Broken(reason))) => {
            on_heap(|| finish(&run, &nano, RunStatus::Failed, Ending::failed(reason))).await?;
        }
        Some(Err(error)) => {
            let reason = RunFailure::reason(&error).to_owned();
            let ending = Ending {
                may_pass: RunFailure::may_pass(&error),
                ..Ending::failed(reason)
            };
            laravel::report(error);
            on_heap(|| finish(&run, &nano, RunStatus::Failed, ending)).await?;
        }
        None => {
            // It runs none, and what the nano left going there isn't its own...
            if !run.trigger.looks_back() && run.guest_id.is_none() {
                progress.end_commands().await;
            }

            on_heap(|| finish(&run, &nano, RunStatus::Stopped, Ending::default())).await?;
        }
    }

    progress.save_draft(Draft::default().advance());
    progress.changed();

    Ok(())
}

/// Keep a big piece of work off the stack, which has only 2 MB for all of a run. It's made in here, or the
/// caller would still set aside room for it.
#[inline(never)]
pub fn on_heap<F: Future>(work: impl FnOnce() -> F) -> Pin<Box<F>> {
    Box::pin(work())
}

/// A routine may have a check, and then only what that finds gets to a model.
async fn work(run: &mut Run, nano: &Nano, progress: &Progress) -> laravel::Result<Outcome> {
    match on_heap(|| routine_checks::look(run, nano)).await? {
        routine_checks::Next::Work => on_heap(|| converse(run, nano.clone(), progress)).await,
        routine_checks::Next::Skip => Ok(Outcome::Finished(String::new())),
        routine_checks::Next::Fail(reason) => Ok(Outcome::Broken(reason)),
    }
}

async fn converse(run: &mut Run, nano: Nano, progress: &Progress) -> laravel::Result<Outcome> {
    let nano = groups::present(&nano, run.conversation())
        .await?
        .ok_or_else(|| laravel::abort_with(410, "the nano isn't in this chat any more"))?;

    let ready = if run.guest_id.is_some() {
        on_heap(|| get_ready_for_guest(run, nano)).await?
    } else {
        on_heap(|| get_ready(run, nano)).await?
    };

    match ready {
        // All it took to get here is off the stack by now, which the work itself needs...
        Some(ready) => on_heap(|| work_through(run, ready, progress)).await,
        None => Ok(Outcome::Finished(String::new())),
    }
}

/// What a run works with, before its model is asked for the first time.
struct Ready {
    kit: Kit,
    with: With,
    tries: Tries,
    answer: Answered,
    transcript: Transcript,
}

/// Nothing if there's nothing to do.
async fn get_ready(run: &mut Run, nano: Nano) -> laravel::Result<Option<Ready>> {
    if run.subagent_id.is_some() {
        subagents::begins(run).await?;
    } else if !on_heap(|| subagents::take(run)).await? {
        // Something else may have read them first, and then there's nothing to say...
        return Ok(None);
    }

    // Chosen once, so changing a model or key never disturbs a run that already started. Only when it doesn't
    // answer, the run goes on with the one its person picked for that...
    let mut tries = Tries::default();
    let model = tries.first_model(&nano, run).await?;
    let computer = Computer::of(&nano).await?;
    let sum_up_at = User::find_or_fail(run.user_id).await?.summarize_at.into();
    let summarizer = Arc::new(Summarizer::new(Arc::clone(&model), sum_up_at, nano.clone(), run.id).await?);
    let gate = Gate::of(run);
    let gate = if run.subagent_id.is_some() { gate.apart() } else { gate };

    let answer = Answered::take(run, &nano).await?;
    let transcript = Transcript::load(&nano).await?;
    // What the nano is told about its tools goes by it...
    gate.refresh(&nano).await?;
    let connections = if run.trigger.looks_back() {
        Connections::default()
    } else {
        Connections::of(&nano, &gate, &answer.asked_about()).await?
    };

    // Nothing for a subagent, whose work isn't about a message there...
    on_heap(|| groups::hear(run, &nano)).await?;

    let goal = on_heap(|| goals::begins(run)).await?;

    if let Some(goal) = &goal {
        on_heap(|| goals::hear(run, &nano, goal)).await?;
    }

    on_heap(|| history::note_outside(&nano, run)).await?;

    let with = With::new(model, computer.has_screen(run)).await?;
    subagents::works_with(run, with.model.name()).await?;
    let kit = on_heap(|| Kit::for_run(run, &transcript, nano, gate, summarizer, computer, connections))
        .await?
        .keeping_at(goal);

    Ok(Some(Ready {
        kit,
        with,
        tries,
        answer,
        transcript,
    }))
}

/// The same for a guest. The nano has nothing but the artifact there, so nothing else is even looked up.
async fn get_ready_for_guest(run: &mut Run, nano: Nano) -> laravel::Result<Option<Ready>> {
    let mut tries = Tries::default();
    let model = tries.first_model(&nano, run).await?;
    let sum_up_at = User::find_or_fail(run.user_id).await?.summarize_at.into();
    let summarizer = Arc::new(Summarizer::new(Arc::clone(&model), sum_up_at, nano.clone(), run.id).await?);
    let gate = Gate::of(run);
    let answer = Answered::take(run, &nano).await?;
    let transcript = Transcript::load(&nano).await?;
    gate.refresh(&nano).await?;

    let with = With::new(model, false).await?;
    let kit = Kit::for_guest(run, nano, gate, summarizer).await?;

    Ok(Some(Ready {
        kit,
        with,
        tries,
        answer,
        transcript,
    }))
}

/// Ask the model, and go on until there's nothing left to do or someone has to answer.
async fn work_through(run: &Run, ready: Ready, progress: &Progress) -> laravel::Result<Outcome> {
    let Ready {
        kit,
        mut with,
        mut tries,
        answer,
        transcript,
    } = ready;
    let mut prompt = on_heap(|| first_prompt(run, &kit, &with, answer, transcript, progress)).await?;
    let mut so_far = SoFar::new(&kit);

    loop {
        // Only now, because answering old calls and adding held messages both change what's there...
        prompt = kit.with_history(prompt, run).await?;
        prompt = with.model.apply(
            begun::save_before_tools(prompt, run, &kit.nano),
            &kit.nano,
            Purpose::Work,
        );

        let came = follow(prompt, run, &kit, &with.model, progress, &mut so_far).await;
        // Then it's no failure...
        let came = if kit.gate.has_paused() {
            Ok(Outcome::NeedsApproval)
        } else {
            came
        };

        prompt = match came {
            Ok(Outcome::NeedsApproval) => {
                let asked_about = kit.gate.asked_about();

                if !asked_about.is_empty() {
                    on_heap(|| waiting::reopen(&kit.nano, &asked_about)).await?;
                }

                let Some(decisions) = settle(run, &kit).await? else {
                    return Ok(Outcome::NeedsApproval);
                };

                kit.begin(&with, run, progress)
                    .approvals(decisions)
                    .meta(meta(run, run.trigger))
            }
            Ok(outcome) => return Ok(outcome),
            // Whatever went wrong on the last turn, the work before it is there to go on from...
            Err(error) if kit.repeats.is_over() => {
                laravel::report(with.model.explain(error));

                let said = so_far.cut_off.take().unwrap_or_default();

                return Ok(so_far.reached_limit(LastTurn::unfinished(said)));
            }
            Err(error) => {
                on_heap(|| go_on_after(error, run, &kit, &mut with, &mut tries, &mut so_far, progress)).await?
            }
        };
    }
}

/// What came of what a run asked before it waited.
struct Answered {
    approved: Option<bool>,
    reviewed: Option<Vec<Reviewed>>,
    moved: waiting::Moved,
}

impl Answered {
    /// An answer counts once. If this stops partway, asking again beats running something twice.
    async fn take(run: &mut Run, nano: &Nano) -> laravel::Result<Self> {
        // Not taken out of `run`, or `update!` would see no change and leave it there...
        let approved = run.approved;
        let reviewed = run.review.clone().map(|reviewed| reviewed.0);
        let moved = db::transaction(async |_tx| {
            let moved = waiting::make_way(nano, run).await?;

            update!(run {
                approved: None,
                review: None::<Json<Vec<Reviewed>>>,
                waits_in: None::<u64>,
            })
            .await?;

            Ok(moved)
        })
        .await?;

        Ok(Self {
            approved,
            reviewed,
            moved,
        })
    }

    fn items(&self) -> impl Iterator<Item = &Reviewed> {
        self.reviewed.iter().flatten()
    }

    /// The connected tools it's about, as they were then.
    fn asked_about(&self) -> Versions {
        self.items()
            .filter_map(|item| Some((item.tool.clone(), item.version.clone()?)))
            .collect()
    }

    /// Show the nano again what it was shown before it waited.
    fn restore(&self, shown: &Shown) {
        for item in self.items() {
            if let Some(entry) = &item.entry {
                shown.restore(entry.id, entry.text.clone());
            }

            if let Some(skill) = &item.skill {
                shown.add_skill(skill.clone());
            }
        }
    }
}

/// What a run begins with: the answer to what it asked, the message it's for, or a note that it was interrupted.
async fn first_prompt(
    run: &Run,
    kit: &Kit,
    with: &With,
    answer: Answered,
    mut transcript: Transcript,
    progress: &Progress,
) -> laravel::Result<PendingPrompt<NanoAgent>> {
    let nano = &kit.nano;
    let begin = || kit.begin(with, run, progress);
    let pending = transcript.pending_approvals();

    if let (Some(approved), false) = (answer.approved, pending.is_empty()) {
        answer.restore(&kit.shown);

        let decisions = if run.expired {
            Decisions::reject_all(NOBODY_ANSWERED)
        } else {
            let tools = kit.agent(with, run, progress).tools();
            let offers = |tool: &str| tools.find(tool).is_some();

            approvals::resolve(
                nano,
                approved,
                answer.reviewed.as_deref(),
                &pending,
                &kit.gate,
                answer.moved,
                offers,
            )
            .await?
        };

        return Ok(begin().approvals(decisions).meta(meta(run, run.trigger)));
    }

    transcript.settle_interrupted_calls(nano).await?;

    if run.prompt_saved || deliveries::recognise(nano, run).await? {
        Ok(begin().prompt(INTERRUPTED).meta(meta(run, Trigger::Recovery)))
    } else {
        deliver(begin(), run, nano, progress, true).await
    }
}

/// Answer what a run asks, as far as its rules do. Returns None if a person has to, and saves what they're asked.
async fn settle(run: &Run, kit: &Kit) -> laravel::Result<Option<Decisions>> {
    let reviewed = match on_heap(|| approvals::settle(run, &kit.nano, &kit.gate, &kit.shown)).await? {
        Settled::Resume(decisions) => return Ok(Some(decisions)),
        // Nobody was there half an hour ago, so it doesn't hold up the queue again...
        Settled::Waiting(_) if run.expired => return Ok(Some(Decisions::reject_all(NOBODY_ANSWERED))),
        Settled::Waiting(reviewed) => reviewed,
    };
    let step = Transcript::load(&kit.nano).await?.latest_reply();

    Run::query()
        .filter(Run::id.eq(run.id))
        .update()
        .review(Some(Json(reviewed)))
        .waits_in(step)
        .browser_taken(false)
        .waiting_since(Some(laravel::now()))
        .await?;

    Ok(None)
}

/// What a run goes on with after its model didn't answer. Fails if it can't.
async fn go_on_after(
    error: laravel::Error,
    run: &Run,
    kit: &Kit,
    with: &mut With,
    tries: &mut Tries,
    so_far: &mut SoFar,
    progress: &Progress,
) -> laravel::Result<PendingPrompt<NanoAgent>> {
    let (nano, summarizer) = (&kit.nano, &kit.summarizer);

    // It goes on from what's saved, with less of it...
    if tries.may_shorten(&error, so_far) {
        laravel::report(RunFailure::too_long());
        summarizer.was_too_long(tries.too_long).await?;

        return again(kit, with, run, progress, so_far).await;
    }

    // Without its picture a nano may have nothing to go on, so a provider that only failed gets it once more...
    let is_first_hiccup = RunFailure::may_be_a_hiccup(&error) && !tries.has_tried_again();

    // They were only ever in the request, so the run goes on from what it has...
    if RunFailure::may_be_its_contents(&error) && !is_first_hiccup && with.pictures.give_up() {
        if RunFailure::may_be_an_image(&error) {
            with.model.cannot_see().await?;
        }

        laravel::report(RunFailure::cannot_see());
        Transcript::load(nano).await?.settle_interrupted_calls(nano).await?;

        return Ok(kit
            .begin(with, run, progress)
            .prompt(NO_PICTURES)
            .meta(meta(run, Trigger::Recovery)));
    }

    // Read from the provider's own error, before that's turned into words for the owner...
    if RunFailure::may_be_an_image(&error) {
        if computers::has_shown(nano.id, run.id).await? {
            with.model.cannot_see().await?;

            return Err(RunFailure::cannot_see().into());
        }

        if deliveries::forget_unanswered_images(nano).await? {
            // A person can send something else. Between nanos, the file on its computer has to do...
            if run.trigger == Trigger::Message || so_far.steps > 0 {
                return Err(RunFailure::refused_image().into());
            }

            laravel::report(RunFailure::refused_image());
            deliveries::take_back(nano, run).await?;

            return deliver(kit.begin(with, run, progress), run, nano, progress, false).await;
        }
    }

    if !summarizer.is_stuck() && so_far.asked.is_some_and(|asked| asked.elapsed() >= ANSWER_TIME) {
        laravel::report(with.model.explain(error));

        return Err(RunFailure::out_of_time().into());
    }

    let wait = RunFailure::asked_to_wait(&error);
    let error = match TooLong::read(&error) {
        Some(_) => RunFailure::too_long().into(),
        None => with.model.explain(error),
    };

    // Nobody waits for a run that's stopped meanwhile, because all of this ends then...
    let next = tries.after(&error, wait, so_far);
    let backup = match next {
        Next::Backup => tries.backup(&with.model, nano, run).await?,
        Next::Again(_) | Next::GiveUp => None,
    };

    if let Next::Again(pause) = next {
        laravel::report(error);
        tokio::time::sleep(pause).await;
    } else if let Some(backup) = backup {
        laravel::report(error);
        summarizer.go_on_with(Arc::clone(&backup)).await?;
        *with = With::new(backup, kit.computer.has_screen(run)).await?;
        subagents::works_with(run, with.model.name()).await?;
    } else if summarizer.go_without() {
        // Its work goes on with less to read...
        laravel::report(error);
        tries.start_over();
    } else {
        return Err(error);
    }

    again(kit, with, run, progress, so_far).await
}

/// Have a nano go on from what's saved, after its model didn't answer. Nobody says anything, unless its last
/// answer broke off.
async fn again(
    kit: &Kit,
    with: &With,
    run: &Run,
    progress: &Progress,
    so_far: &mut SoFar,
) -> laravel::Result<PendingPrompt<NanoAgent>> {
    Transcript::load(&kit.nano)
        .await?
        .settle_interrupted_calls(&kit.nano)
        .await?;

    let agent = kit.resume(with, run, progress);

    Ok(if so_far.cut_off.take().is_some() {
        agent.prompt(BROKE_OFF).meta(meta(run, Trigger::Recovery))
    } else {
        agent.meta(meta(run, run.trigger))
    })
}

/// Give the model the message a run is for, with its files. Not every model can look at images.
async fn deliver(
    agent: ForUser<NanoAgent>,
    run: &Run,
    nano: &Nano,
    progress: &Progress,
    with_images: bool,
) -> laravel::Result<PendingPrompt<NanoAgent>> {
    // The owner is back, so the nano can read what it missed. In a group it could answer that in front of others...
    if is_message(run) && !run.among_others {
        for held in held_for(nano, run.conversation(), run).await? {
            deliveries::catch_up(nano, &held).await?;
        }
    }

    deliveries::forget_older_images(nano).await?;

    let mut delivery = on_heap(|| Delivery::prepare(nano, run)).await?;

    if !with_images {
        delivery.drop_images();
    }

    let delivery = Arc::new(delivery);
    let prompt = delivery
        .attachments()
        .fold(agent.prompt(delivery.text()), PendingPrompt::attach)
        .meta(meta(run, run.trigger));

    let (conversation_id, changed) = (nano.conversation_id.clone(), progress.announcer());

    // By now the framework has saved the prompt, and it hasn't called the provider yet...
    Ok(prompt.on_start(move |_, _, _| {
        let (delivery, conversation_id, changed) = (Arc::clone(&delivery), conversation_id.clone(), changed.clone());

        async move {
            match delivery.settle(&conversation_id).await {
                Ok(()) => changed(),
                Err(error) => laravel::report(error),
            }
        }
    }))
}

async fn follow(
    prompt: PendingPrompt<NanoAgent>,
    run: &Run,
    kit: &Kit,
    model: &ChosenModel,
    progress: &Progress,
    so_far: &mut SoFar,
) -> laravel::Result<Outcome> {
    let nano = &kit.nano;
    let mut events: Stream<String> = prompt.stream();
    let mut draft = Draft::of(run.id);
    let mut last_sent = Instant::now();
    let mut unsent = false;

    loop {
        let next = tokio::select! {
            next = events.next() => next,
            () = tokio::time::sleep_until(last_sent + DRAFT_INTERVAL), if unsent => {
                progress.publish_draft(draft.advance());
                last_sent = Instant::now();
                unsent = false;
                continue;
            }
        };

        let Some(event) = next else {
            return Err(RunFailure::broke_off().into());
        };

        let event = match event {
            // The framework drops what did arrive...
            Err(error) if RunFailure::is_broken_off(&error) && !draft.text.trim().is_empty() => {
                deliveries::save_cut_short(nano, run, &draft.text).await?;
                so_far.cut_off = Some(draft.text);

                return Err(error);
            }
            event => event?,
        };
        so_far.thinking.hear(&event);

        match event {
            // The framework saves everything before it starts the next step...
            Event::StepStart { .. } => {
                so_far.asked = Some(Instant::now());
                draft.clear();
                unsent = false;
                progress.save_draft(draft.advance());
                progress.changed();
            }
            Event::TextDelta { delta, .. } => {
                draft.text.push_str(&delta);
                unsent = true;
            }
            Event::ToolCall(call) => {
                draft.called(call);
                unsent = true;
            }
            Event::ToolResult { result, .. } => {
                so_far.calls += 1;
                so_far.refused += usize::from(result.denied);

                // The nano keeps seeing what a routine's run came to, long after its calls are gone...
                if run.trigger == Trigger::Routine && Declared::showed_outside(&result) {
                    kit.gate.saw_outside().await?;
                }

                // It ran, whatever happens to its card...
                if let Err(error) = pull_requests::notice(nano, run, &result).await {
                    laravel::report(error);
                }

                draft.returned(&result);
                unsent = true;
            }
            Event::StepFinish(step) => {
                so_far.steps += 1;
                so_far.held_up(run).await?;

                if let Err(failure) = model.check_finished(&step) {
                    deliveries::mark_cut_short(nano).await?;
                    so_far.cut_off = Some(step.text);

                    return Err(failure.into());
                }

                // Saying nothing gets nobody further, or it would be asked again without end...
                if !step.text.trim().is_empty() || !step.tool_calls.is_empty() {
                    so_far.finished += 1;
                }
            }
            Event::Finished(response) => {
                let is_over = so_far.repeats.is_over();

                if response.is_awaiting_approval() && !is_over {
                    return Ok(Outcome::NeedsApproval);
                }

                // Its nano has to know that there's more to it. A person sees that for themselves...
                if run.subagent_id.is_some() && response.finish_reason == FinishReason::Length {
                    return Ok(so_far.reached_limit(LastTurn::CutOff(response.text)));
                }

                // After some work, that can be all there is to it, such as when it gave files. It may have done that
                // before the server restarted...
                let says_nothing = so_far.finished == 0 && so_far.calls == 0 && response.text.trim().is_empty();

                if says_nothing && !is_over && !run.may_pass && !goals::has_used_tools(nano, run).await? {
                    return Err(RunFailure::no_answer(response.finish_reason).into());
                }

                if !is_over {
                    return Ok(Outcome::Finished(response.text));
                }

                // It can still call a tool on its last turn. That never runs, and isn't an answer...
                return Ok(so_far.reached_limit(match response.stopped_by {
                    StoppedBy::Model if !response.text.trim().is_empty() => LastTurn::Answered(response.text),
                    _ => LastTurn::unfinished(response.text),
                }));
            }
            _ => {}
        }
    }
}
