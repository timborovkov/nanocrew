use laravel::ai::PendingApproval;
use serde::Serialize;

use crate::actions::runs;
use crate::actions::transcripts::{Draft, Entry, Transcript};
use crate::models::{Nano, Run, RunStatus};
use crate::services::runner::Runner;

/// Everything a chat page shows.
#[derive(Serialize)]
pub struct Chat {
    entries: Vec<Entry>,
    approvals: Vec<PendingApproval>,
    /// The message those calls are in, to send back with an answer.
    approvals_in: Option<u64>,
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
}

pub async fn load(nano: &Nano) -> laravel::Result<Chat> {
    let runner = laravel::resolve::<Runner>().await?;
    let transcript = Transcript::load(nano).await?;

    let unfinished = runs::unfinished(vec![nano.id]).await?;
    let waiting = unfinished.iter().any(|run| run.status == RunStatus::Waiting);

    let latest = Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .order_by(Run::id.desc())
        .first()
        .await?;

    Ok(Chat {
        approvals_in: transcript.latest_reply(),
        entries: transcript.entries(),
        approvals: if waiting {
            transcript.pending_approvals()
        } else {
            Vec::new()
        },
        working: !waiting && !unfinished.is_empty(),
        queued: unfinished
            .into_iter()
            .filter(|run| !run.prompt_saved)
            .map(|run| Queued {
                id: run.id,
                text: run.prompt,
            })
            .collect(),
        draft: runner.draft(nano.id),
        error: latest.and_then(|run| run.error),
    })
}
