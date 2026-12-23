use std::collections::{HashMap, HashSet};

use serde::Serialize;

use crate::actions::approvals::{self, Offer, Question};
use crate::actions::delegation::{Errand, Teamwork};
use crate::actions::replies::{self, Quote};
use crate::actions::transcripts::{Draft, Entry, ToolUse, Transcript};
use crate::actions::uploads::{self, Sent};
use crate::actions::waiting::Step;
use crate::actions::{helpers, runs};
use crate::models::{Helper, Nano, Run, RunStatus, Trigger};
use crate::services::runner::Runner;
use crate::services::sandbox::Sandbox;

/// Everything a chat page shows.
#[derive(Serialize)]
pub struct Chat {
    entries: Vec<Entry>,
    /// How the runs behind the entries went, by their ID.
    runs: HashMap<u64, Work>,
    /// What waits for the owner, oldest first. The nano may have moved on to something else.
    cards: Vec<Card>,
    teamwork: Teamwork,
    helpers: Vec<Helper>,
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
}

/// The calls of one step that wait for one answer.
#[derive(Serialize)]
pub struct Card {
    /// The message they're in, to send back with the answer.
    message_id: u64,
    questions: Vec<Question>,
    /// What "Always allow" would save for them.
    offer: Option<Offer>,
    /// Who the work is for, when that's another nano.
    errand: Option<Errand>,
}

#[derive(Serialize)]
struct Queued {
    id: u64,
    key: String,
    text: String,
    files: Vec<Sent>,
    reply_to: Option<Quote>,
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

/// Part of a chat that the page doesn't show, around one message.
#[derive(Serialize)]
pub struct Earlier {
    entries: Vec<Entry>,
    runs: HashMap<u64, Work>,
    /// The key of the entry it comes before.
    before: Option<String>,
    /// Whether there are messages between this part and what's around it that aren't here.
    gap_before: bool,
    gap_after: bool,
}

impl Chat {
    /// The pages it shows a card for.
    pub fn pages(&self) -> HashSet<u64> {
        made_pages(self.entries.iter(), &self.draft.tools).collect()
    }
}

/// The pages that a nano made here, which show as cards.
pub fn made_pages<'a>(
    entries: impl Iterator<Item = &'a Entry>,
    written: impl IntoIterator<Item = &'a ToolUse>,
) -> impl Iterator<Item = u64> {
    let used = entries.filter_map(|entry| match entry {
        Entry::Used(tool) => Some(tool),
        _ => None,
    });

    used.chain(written).filter_map(ToolUse::made_page)
}

pub async fn load(nano: &Nano) -> laravel::Result<Chat> {
    let runner = laravel::resolve::<Runner>().await?;
    let sandbox = laravel::resolve::<Sandbox>().await?;

    // Read before the conversation, so a message that's added to it in between is in both and can
    // be left out here. The other way around, it would be in neither...
    let mut unfinished = runs::unfinished(vec![nano.id]).await?;
    unfinished.retain(|run| run.group_id.is_none());
    let held = runs::held(nano).await?;
    let transcript = Transcript::load(nano).await?;
    let read = transcript.run_ids();
    let cards = cards(nano, &unfinished).await?;
    let working = unfinished.iter().any(|run| run.status != RunStatus::Waiting);

    // Held messages are older than any that still wait for their turn...
    let unread: Vec<Run> = held
        .into_iter()
        .chain(unfinished)
        // The owner didn't write these, so they only show once there's work to go with them...
        .filter(|run| !matches!(run.trigger, Trigger::Request | Trigger::Answer | Trigger::Routine))
        .filter(|run| !run.prompt_saved && !read.contains(&run.id))
        .collect();
    let mut files = files_of(&read, &unread).await?;
    let (runs, mut quotes) = runs_of(nano, &transcript, &unread).await?;

    let latest = runs::latest(nano, None).await?.filter(|_| !working);
    let (error, note) = how_it_went(latest);

    Ok(Chat {
        entries: transcript.entries(&files, &quotes, &transcript.hidden(nano).await?),
        runs,
        cards,
        teamwork: Teamwork::load(&[nano], None, transcript.exchange_ids()).await?,
        helpers: helpers::of_calls(transcript.helper_calls(), vec![nano.id]).await?,
        working,
        starting_computer: sandbox.starting(&nano.sandbox).is_some(),
        queued: unread
            .into_iter()
            .map(|run| Queued {
                id: run.id,
                key: replies::key_of_run(run.id),
                reply_to: quotes.remove(&run.id),
                text: run.prompt,
                files: files.remove(&run.id).unwrap_or_default(),
            })
            .collect(),
        draft: runner.draft(nano.id, None),
        error,
        note,
    })
}

/// Why the latest run failed, or what else its owner should know about it.
pub fn how_it_went(latest: Option<Run>) -> (Option<String>, Option<String>) {
    match latest {
        Some(run) if run.status == RunStatus::Completed => (None, run.error),
        Some(run) => (why_it_failed(run), None),
        None => (None, None),
    }
}

fn why_it_failed(run: Run) -> Option<String> {
    let error = run.error?;

    Some(match run.routine_name {
        Some(name) => format!("The routine “{name}” failed. {error}"),
        None => error,
    })
}

/// The chat around a message that `load` leaves out. Nothing if it's gone, or `load` has it.
pub async fn around(nano: &Nano, key: &str) -> laravel::Result<Option<Earlier>> {
    let Some(row) = replies::find(nano, key).await?.and_then(|original| original.row) else {
        return Ok(None);
    };
    let Some(part) = Transcript::load(nano).await?.around(nano, row).await? else {
        return Ok(None);
    };
    let files = files_of(&part.transcript.run_ids(), &[]).await?;
    let (runs, quotes) = runs_of(nano, &part.transcript, &[]).await?;

    Ok(Some(Earlier {
        entries: part.transcript.entries(&files, &quotes, &[]),
        runs,
        before: part.before,
        gap_before: part.gap_before,
        gap_after: part.gap_after,
    }))
}

/// How the runs behind a part of the chat went, and which messages theirs answer.
async fn runs_of(
    nano: &Nano,
    transcript: &Transcript,
    unread: &[Run],
) -> laravel::Result<(HashMap<u64, Work>, HashMap<u64, Quote>)> {
    let runs = Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .filter(Run::id.is_in(transcript.all_run_ids()))
        .get()
        .await?;
    let answers: Vec<_> = runs
        .iter()
        .chain(unread)
        .filter_map(|run| Some((run.id, run.reply_to.as_deref()?)))
        .collect();
    let quotes = replies::quotes(nano, answers.iter().map(|(_, key)| *key)).await?;

    let answers = answers
        .into_iter()
        .filter_map(|(id, key)| Some((id, quotes.get(key)?.clone())))
        .collect();

    Ok((runs.into_iter().map(|run| (run.id, Work::from(run))).collect(), answers))
}

/// What a nano's runs wait for in one chat. The nano has to be the one that's present there.
pub async fn cards(nano: &Nano, unfinished: &[Run]) -> laravel::Result<Vec<Card>> {
    let mut cards = Vec::new();

    for run in unfinished.iter().filter(|run| run.status == RunStatus::Waiting) {
        let Some(message_id) = run.waits_in else { continue };
        let Some(step) = Step::load(nano, message_id).await? else {
            continue;
        };
        let questions = approvals::questions(nano, run, step.pending()).await?;

        cards.push(Card {
            message_id,
            offer: approvals::offer(&questions),
            errand: Errand::of(run).await?,
            questions,
        });
    }

    cards.sort_by_key(|card| card.message_id);

    Ok(cards)
}

/// The files each message came with, by run.
async fn files_of(read: &[u64], unread: &[Run]) -> laravel::Result<HashMap<u64, Vec<Sent>>> {
    let run_ids = read.iter().copied().chain(unread.iter().map(|run| run.id));
    let mut files: HashMap<u64, Vec<Sent>> = HashMap::new();

    for upload in uploads::of_runs(run_ids.collect()).await? {
        files.entry(upload.run_id).or_default().push(Sent::from(&upload));
    }

    Ok(files)
}
