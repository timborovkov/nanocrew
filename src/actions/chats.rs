use std::collections::{HashMap, HashSet};

use serde::Serialize;

use crate::actions::approvals::{self, Offer, Question};
use crate::actions::runs;
use crate::actions::transcripts::{Draft, Entry, ToolUse, Transcript};
use crate::actions::uploads::{self, Sent};
use crate::models::{Nano, Run, RunStatus, Trigger};
use crate::services::runner::Runner;
use crate::services::sandbox::Sandbox;

/// Everything a chat page shows.
#[derive(Serialize)]
pub struct Chat {
    entries: Vec<Entry>,
    approvals: Vec<Question>,
    /// What "Always allow" would save for them.
    approval_offer: Option<Offer>,
    /// The message those calls are in, to send back with an answer.
    approvals_in: Option<u64>,
    /// Messages the nano hasn't read yet.
    queued: Vec<Queued>,
    draft: Draft,
    working: bool,
    /// Whether its computer is starting, which can take minutes.
    starting_computer: bool,
    /// Why the latest run failed, until the next one starts.
    error: Option<String>,
}

#[derive(Serialize)]
struct Queued {
    id: u64,
    text: String,
    files: Vec<Sent>,
}

impl Chat {
    /// The pages it shows a card for.
    pub fn pages(&self) -> HashSet<u64> {
        let used = self.entries.iter().filter_map(|entry| match entry {
            Entry::Used(tool) => Some(tool),
            _ => None,
        });

        used.chain(&self.draft.tools).filter_map(ToolUse::made_page).collect()
    }
}

pub async fn load(nano: &Nano) -> laravel::Result<Chat> {
    let runner = laravel::resolve::<Runner>().await?;
    let sandbox = laravel::resolve::<Sandbox>().await?;

    // Read before the conversation, so a message that's added to it in between is in both and can
    // be left out here. The other way around, it would be in neither...
    let unfinished = runs::unfinished(vec![nano.id]).await?;
    let held = runs::held(nano).await?;
    let transcript = Transcript::load(nano).await?;
    let read = transcript.run_ids();
    let questions = match unfinished.iter().find(|run| run.status == RunStatus::Waiting) {
        Some(run) => Some(approvals::questions(nano, run, transcript.pending_approvals()).await?),
        None => None,
    };

    let working = questions.is_none() && !unfinished.is_empty();

    // Held messages are older than any that still wait for their turn...
    let unread: Vec<Run> = held
        .into_iter()
        .chain(unfinished)
        // Nobody wrote a routine's message, so it only shows once there's work to go with it...
        .filter(|run| run.trigger != Trigger::Routine)
        .filter(|run| !run.prompt_saved && !read.contains(&run.id))
        .collect();
    let mut files = files_of(&read, &unread).await?;

    let latest = Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .filter(Run::status.ne(RunStatus::Steered))
        .order_by(Run::id.desc())
        .first()
        .await?;

    Ok(Chat {
        approvals_in: transcript.latest_reply(),
        entries: transcript.entries(nano, &files).await?,
        approval_offer: questions.as_deref().and_then(approvals::offer),
        approvals: questions.unwrap_or_default(),
        working,
        starting_computer: sandbox.starting(&nano.sandbox).is_some(),
        queued: unread
            .into_iter()
            .map(|run| Queued {
                id: run.id,
                text: run.prompt,
                files: files.remove(&run.id).unwrap_or_default(),
            })
            .collect(),
        draft: runner.draft(nano.id),
        error: latest.and_then(why_it_failed),
    })
}

fn why_it_failed(run: Run) -> Option<String> {
    let error = run.error?;

    Some(match run.routine_name {
        Some(name) => format!("The routine “{name}” failed. {error}"),
        None => error,
    })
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
