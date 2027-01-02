use std::collections::HashMap;

use laravel::ai::Role;
use serde::Serialize;

use crate::actions::approvals::{self, Offer, Question};
use crate::actions::delegation::{Errand, Mentioned, Teamwork};
use crate::actions::message_queue::{self, Queue};
use crate::actions::people::{self, Writer};
use crate::actions::replies::{self, Quote, Within};
use crate::actions::subagents::{self, Shown};
use crate::actions::transcripts::{Draft, Entry, ToolUse, Transcript};
use crate::actions::uploads::{self, Sent};
use crate::actions::waiting::Step;
use crate::actions::{
    awaited_commands, coding_steps, goals, groups, meetings, own_commands, phone_calls, pull_requests, questions, runs,
};
use crate::models::{Nano, Person, Room, Run, RunStatus, Trigger, User};
use crate::services::runner::Runner;
use crate::services::sandbox::Sandbox;

/// Everything a chat page shows.
#[derive(Serialize)]
pub struct Chat {
    entries: Vec<Entry>,
    /// How the runs behind the entries went, by their ID.
    runs: HashMap<u64, Work>,
    /// What waits for an answer, oldest first. The nano may have moved on to something else.
    cards: Vec<Card>,
    teamwork: Teamwork,
    /// The ones it started here, and all that are at work for this chat.
    subagents: Vec<Shown>,
    /// The pull requests that have their card here, for whoever they're for.
    pulls: Vec<pull_requests::Shown>,
    /// What the nano writes when it has nothing to say.
    pass: &'static str,
    /// Messages the nano hasn't read yet.
    queued: Vec<Queued>,
    draft: Draft,
    working: bool,
    /// Whether its computer is starting, which can take minutes.
    starting_computer: bool,
    /// Why the latest run failed, until the next one starts.
    error: Option<String>,
    /// What there is to know about it if it didn't.
    note: Option<String>,
    /// What whoever is looking has queued.
    queue: Queue,
    /// What the nano keeps at for them.
    goal: Option<goals::Shown>,
    meetings: Vec<meetings::Shown>,
    calls: Vec<phone_calls::Shown>,
    commands: Vec<awaited_commands::Shown>,
    /// What its coding agents did for whoever is looking, and are at.
    coding: Vec<coding_steps::Shown>,
}

/// The calls of one step that wait for one answer.
#[derive(Serialize)]
pub struct Card {
    /// The message they're in, to send back with the answer.
    message_id: u64,
    /// Who has to answer, if that's someone other than whoever is looking. What they're asked isn't
    /// told then.
    person: Option<String>,
    questions: Vec<Question>,
    /// What "Always allow" would save for them.
    offer: Option<Offer>,
    /// Who the work is for, when that's another nano.
    errand: Option<Errand>,
}

#[derive(Serialize)]
struct Queued {
    id: u64,
    /// Who wrote it, if that's someone else.
    writer: Option<String>,
    key: String,
    text: String,
    /// What it came from, such as an artifact.
    trigger: Trigger,
    /// The option of the nano's question they clicked to send it.
    picked: Option<String>,
    files: Vec<Sent>,
    replies: Vec<Quote>,
}

#[derive(Serialize)]
pub struct Work {
    status: RunStatus,
    /// How long the nano worked, without the time it waited for an answer.
    worked_ms: u64,
    /// Whether the nano may leave a group's message to the others.
    may_pass: bool,
}

impl From<Run> for Work {
    fn from(run: Run) -> Self {
        Self {
            status: run.status,
            worked_ms: run.worked_ms,
            may_pass: run.may_pass,
        }
    }
}

/// Part of a chat that the page doesn't show, around one message. In a group, each entry also says whose it is.
#[derive(Serialize)]
pub struct Earlier<E = Entry> {
    pub entries: Vec<E>,
    pub runs: HashMap<u64, Work>,
    pub pulls: Vec<pull_requests::Shown>,
    /// What nanos asked each other there.
    pub exchanges: Vec<Mentioned>,
    /// The key of the entry it comes before.
    pub before: Option<String>,
    /// Whether there are messages between this part and what's around it that aren't here.
    pub gap_before: bool,
    pub gap_after: bool,
}

impl Chat {
    /// The pages it names, and whether it shows a card with some of each.
    pub fn pages(&self) -> HashMap<u64, bool> {
        saved_pages(self.entries.iter(), &self.draft.tools)
    }
}

/// The pages that a nano made or changed here. Those it made show as cards.
pub fn saved_pages<'a>(
    entries: impl Iterator<Item = &'a Entry>,
    written: impl IntoIterator<Item = &'a ToolUse>,
) -> HashMap<u64, bool> {
    let used = entries.filter_map(|entry| match entry {
        Entry::Used(tool) => Some(tool),
        _ => None,
    });

    let mut pages = HashMap::new();

    for (id, is_made) in used.chain(written).filter_map(ToolUse::saved_page) {
        *pages.entry(id).or_default() |= is_made;
    }

    pages
}

/// The chat that this nano is loaded for, as this person may see it. What a nano asks someone else,
/// and why something of theirs failed, is only for them.
pub async fn load(nano: &Nano, viewer: impl Into<Person>) -> laravel::Result<Chat> {
    let viewer = viewer.into();
    let runner = laravel::resolve::<Runner>().await?;
    let sandbox = laravel::resolve::<Sandbox>().await?;

    // Read before the conversation, so a message that's added to it in between is in both and can
    // be left out here. The other way around, it would be in neither...
    let room = groups::room_of(nano).await?;
    let chat = room.chat(nano.id);
    let queue = message_queue::load(chat, viewer).await?;
    let mut unfinished = runs::unfinished(vec![nano.id]).await?;
    unfinished.retain(|run| run.conversation() == chat);
    let held = runs::held(nano, chat).await?;
    let transcript = Transcript::load(nano).await?;
    let read = transcript.run_ids();
    let cards = cards(nano, &unfinished, viewer).await?;
    let working = unfinished.iter().any(|run| run.status != RunStatus::Waiting);

    // Held messages are older than any that still wait for their turn...
    let unread: Vec<Run> = held
        .into_iter()
        .chain(unfinished)
        // The owner didn't write these, so they only show once there's work to go with them...
        .filter(|run| {
            !matches!(
                run.trigger,
                Trigger::Request
                    | Trigger::Answer
                    | Trigger::Routine
                    | Trigger::Report
                    | Trigger::Goal
                    | Trigger::Meeting
                    | Trigger::Call
                    | Trigger::Command
                    | Trigger::Inbox
                    | Trigger::Learning
                    | Trigger::WorkReport
            )
        })
        .filter(|run| !run.prompt_saved && !read.contains(&run.id))
        .collect();
    let mut files = files_of(viewer, &read, &unread).await?;
    let (runs, mut quotes, prompts) = runs_of(nano, viewer, &transcript, &unread).await?;

    let mut run_ids = transcript.every_run();
    run_ids.extend(unread.iter().map(|run| run.id));

    let latest = runs::latest(nano, chat).await?;
    run_ids.extend(latest.as_ref().map(|run| run.id));

    let writers = people::writers(&run_ids).await?;
    let other = |run_id: u64| -> Option<String> {
        let writer: &Writer = writers.get(&run_id)?;

        (writer.person_id != viewer.id()).then(|| writer.name.clone())
    };
    let latest = latest.filter(|_| !working);
    let other_latest = latest.as_ref().and_then(|run| other(run.id));
    let (error, note) = how_it_went(latest, other_latest);
    let mut commands = awaited_commands::shown(nano, room, viewer).await?;
    commands.extend(own_commands::shown(nano, room, viewer).await?);

    let mut entries = transcript.entries(
        viewer,
        &writers,
        &files,
        &quotes,
        &prompts,
        &transcript.hidden(nano).await?,
    );
    questions::fill(&mut entries, viewer).await?;
    let is_main = room == Room::MAIN;

    Ok(Chat {
        entries,
        runs,
        cards,
        teamwork: Teamwork::load(&[nano.id], room, transcript.exchange_ids(), viewer).await?,
        subagents: subagents::shown(transcript.subagent_calls(), vec![nano.id], room, viewer).await?,
        pulls: pull_requests::shown(viewer, transcript.every_run()).await?,
        pass: groups::PASS,
        working,
        starting_computer: sandbox.starting(&nano.sandbox).is_some(),
        queued: unread
            .into_iter()
            .map(|run| Queued {
                id: run.id,
                writer: other(run.id),
                key: replies::key_of_run(run.id),
                replies: quotes.remove(&run.id).unwrap_or_default(),
                text: run.prompt,
                trigger: run.trigger,
                picked: run.picked,
                files: files.remove(&run.id).unwrap_or_default(),
            })
            .collect(),
        draft: runner.draft(nano.id, chat).seen_by(viewer),
        error,
        note,
        queue,
        // These are only ever in the main chat...
        goal: if is_main {
            goals::shown(nano, viewer).await?
        } else {
            None
        },
        meetings: if is_main {
            meetings::shown(nano, viewer).await?
        } else {
            Vec::new()
        },
        calls: if is_main {
            phone_calls::shown(nano, viewer).await?
        } else {
            Vec::new()
        },
        commands,
        coding: coding_steps::shown(nano, room, viewer, transcript.coding_sessions()).await?,
    })
}

/// Why the latest run failed, or what else its person should know about it. The reason can say
/// something about their account, so `other` people's isn't told.
pub fn how_it_went(latest: Option<Run>, other: Option<String>) -> (Option<String>, Option<String>) {
    match latest {
        // It can be about their rules...
        Some(run) if run.status == RunStatus::Completed => (None, run.error.filter(|_| other.is_none())),
        Some(run) => (why_it_failed(run, other), None),
        None => (None, None),
    }
}

fn why_it_failed(run: Run, other: Option<String>) -> Option<String> {
    let error = run.error?;

    if let Some(other) = other {
        return Some(match run.routine_name {
            Some(name) => format!("The routine “{name}” failed. {other} can see why."),
            None => format!("This failed for {other}, who can see why."),
        });
    }

    Some(match run.routine_name {
        Some(name) => format!("The routine “{name}” failed. {error}"),
        None => error,
    })
}

/// The chat around a message that `load` leaves out, as this person may see it. Nothing if it's gone, or
/// `load` has it.
pub async fn around(nano: &Nano, viewer: impl Into<Person>, key: &str) -> laravel::Result<Option<Earlier>> {
    let viewer = viewer.into();
    let Some(row) = replies::row_of(nano, key).await? else {
        return Ok(None);
    };
    let Some(part) = Transcript::load(nano).await?.around(nano, row).await? else {
        return Ok(None);
    };
    let files = files_of(viewer, &part.transcript.run_ids(), &[]).await?;
    let (runs, quotes, prompts) = runs_of(nano, viewer, &part.transcript, &[]).await?;
    let writers = people::writers(&part.transcript.every_run()).await?;

    let mut entries = part
        .transcript
        .entries(viewer, &writers, &files, &quotes, &prompts, &[]);
    questions::fill(&mut entries, viewer).await?;

    Ok(Some(Earlier {
        entries,
        runs,
        pulls: pull_requests::shown(viewer, part.transcript.every_run()).await?,
        exchanges: Mentioned::load(&[nano.id], part.transcript.exchange_ids(), viewer).await?,
        before: part.before,
        gap_before: part.gap_before,
        gap_after: part.gap_after,
    }))
}

/// What a nano said in a message, if this person's chat shows it.
pub async fn answer(nano: &Nano, viewer: impl Into<Person>, key: &str) -> laravel::Result<Option<String>> {
    let viewer = viewer.into();
    let transcript = Transcript::load(nano).await?;
    let writers = people::writers(&transcript.every_run()).await?;
    let find = |entries: Vec<Entry>| {
        entries.into_iter().find_map(|entry| match entry {
            Entry::Said {
                key: its,
                by: Role::Assistant,
                text,
                ..
            } if its == key => Some(text),
            _ => None,
        })
    };
    let recent = transcript.entries(viewer, &writers, &HashMap::new(), &HashMap::new(), &HashMap::new(), &[]);

    if let Some(text) = find(recent) {
        return Ok(Some(text));
    }

    Ok(around(nano, viewer, key)
        .await?
        .and_then(|earlier| find(earlier.entries)))
}

/// How the runs behind a part of the chat went, which messages theirs answer, and what those say.
async fn runs_of(
    nano: &Nano,
    viewer: Person,
    transcript: &Transcript,
    unread: &[Run],
) -> laravel::Result<(HashMap<u64, Work>, HashMap<u64, Vec<Quote>>, HashMap<u64, String>)> {
    let runs = Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .filter(Run::id.is_in(transcript.every_run()))
        .get()
        .await?;
    let answers: Vec<_> = runs
        .iter()
        .chain(unread)
        .filter(|run| !run.replies.is_empty())
        .collect();
    let keys = answers.iter().flat_map(|run| run.replies.iter());
    let quotes = replies::quotes(Within::Nano(nano), viewer, keys.map(|reply| reply.key.as_str())).await?;
    let answers = answers
        .into_iter()
        .map(|run| (run.id, replies::shown(&run.replies, &quotes)))
        .collect();
    let prompts = runs.iter().map(|run| (run.id, run.prompt.clone())).collect();
    let work = runs.into_iter().map(|run| (run.id, Work::from(run))).collect();

    Ok((work, answers, prompts))
}

/// What a nano's runs wait for in one chat. The nano has to be the one that's present there.
pub async fn cards(nano: &Nano, unfinished: &[Run], viewer: Person) -> laravel::Result<Vec<Card>> {
    let mut cards = Vec::new();

    for run in unfinished.iter().filter(|run| run.status == RunStatus::Waiting) {
        let Some(message_id) = run.waits_in else { continue };

        if Person::from(run) != viewer {
            cards.push(Card {
                message_id,
                person: Some(User::find_or_fail(run.user_id).await?.name),
                questions: Vec::new(),
                offer: None,
                errand: None,
            });
            continue;
        }

        if let Some(asked) = asked(nano, run).await? {
            cards.push(asked.card);
        }
    }

    cards.sort_by_key(|card| card.message_id);

    Ok(cards)
}

/// What a run asks its own person, and what goes with it.
pub struct Asked {
    pub card: Card,
    /// What the nano said along with it.
    pub said: String,
    /// How many other calls in the same step wait for the answer.
    pub held: usize,
}

/// Only for the run's own person. The nano has to be the one that's present in its conversation.
pub async fn asked(nano: &Nano, run: &Run) -> laravel::Result<Option<Asked>> {
    let Some(message_id) = run.waits_in else {
        return Ok(None);
    };
    let Some(step) = Step::load(nano, message_id).await? else {
        return Ok(None);
    };
    let pending = step.pending();
    let open = pending.len();
    let questions = approvals::questions(nano, run, pending).await?;

    Ok(Some(Asked {
        said: step.said(),
        held: open.saturating_sub(questions.len()),
        card: Card {
            message_id,
            person: None,
            offer: approvals::offer(&questions),
            errand: Errand::of(run).await?,
            questions,
        },
    }))
}

/// The files each message came with, by run.
async fn files_of(viewer: Person, read: &[u64], unread: &[Run]) -> laravel::Result<HashMap<u64, Vec<Sent>>> {
    let run_ids = read.iter().copied().chain(unread.iter().map(|run| run.id));
    let mut files: HashMap<u64, Vec<Sent>> = HashMap::new();

    for upload in uploads::seen_by(viewer, run_ids.collect()).await? {
        files.entry(upload.run_id).or_default().push(Sent::from(&upload));
    }

    Ok(files)
}
