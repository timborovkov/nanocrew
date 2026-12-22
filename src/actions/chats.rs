use std::collections::HashMap;

use laravel::ai::PendingApproval;
use serde::Serialize;

use crate::actions::runs;
use crate::actions::transcripts::{Draft, Entry, Transcript};
use crate::actions::uploads::{self, Sent};
use crate::ai::connections::outdated;
use crate::models::{Nano, Run, RunStatus};
use crate::services::runner::Runner;

/// Everything a chat page shows.
#[derive(Serialize)]
pub struct Chat {
    entries: Vec<Entry>,
    approvals: Vec<PendingApproval>,
    /// The message those calls are in, to send back with an answer.
    approvals_in: Option<u64>,
    /// The calls among them that can't go ahead any more, whatever the answer is.
    outdated: Vec<String>,
    /// Messages the nano hasn't read yet.
    queued: Vec<Queued>,
    draft: Draft,
    working: bool,
    /// Why the latest run failed, until the next one starts.
    error: Option<String>,
}

#[derive(Serialize)]
struct Queued {
    id: u64,
    text: String,
    files: Vec<Sent>,
}

pub async fn load(nano: &Nano) -> laravel::Result<Chat> {
    let runner = laravel::resolve::<Runner>().await?;

    // Read before the conversation, so a message that's added to it in between is in both and can
    // be left out here. The other way around, it would be in neither...
    let unfinished = runs::unfinished(vec![nano.id]).await?;
    let held = runs::held(nano).await?;
    let transcript = Transcript::load(nano).await?;
    let read = transcript.run_ids();
    let (approvals, outdated) = match unfinished.iter().find(|run| run.status == RunStatus::Waiting) {
        Some(run) => {
            let approvals = transcript.pending_approvals();
            let outdated = outdated(nano, run, &approvals).await?;
            (approvals, outdated)
        }
        None => Default::default(),
    };
    let waiting = unfinished.iter().any(|run| run.status == RunStatus::Waiting);

    let working = !waiting && !unfinished.is_empty();

    // Held messages are older than any that still wait for their turn...
    let unread: Vec<Run> = held
        .into_iter()
        .chain(unfinished)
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
        entries: transcript.entries(&files),
        approvals,
        outdated,
        working,
        queued: unread
            .into_iter()
            .map(|run| Queued {
                id: run.id,
                text: run.prompt,
                files: files.remove(&run.id).unwrap_or_default(),
            })
            .collect(),
        draft: runner.draft(nano.id),
        error: latest.and_then(|run| run.error),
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
