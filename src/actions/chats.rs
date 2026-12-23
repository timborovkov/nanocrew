use std::collections::HashMap;

use serde::Serialize;

use crate::actions::approvals::{self, Offer, Question};
use crate::actions::people::{self, Writer};
use crate::actions::runs;
use crate::actions::transcripts::{Draft, Entry, Transcript};
use crate::actions::uploads::{self, Sent};
use crate::models::{Nano, Person, Run, RunStatus, Trigger};
use crate::services::runner::Runner;

/// Everything a chat page shows.
#[derive(Serialize)]
pub struct Chat {
    entries: Vec<Entry>,
    approvals: Vec<Question>,
    /// What "Always allow" would save for them.
    approval_offer: Option<Offer>,
    /// The message those calls are in, to send back with an answer.
    approvals_in: Option<u64>,
    /// Who the nano waits for, if that's someone other than whoever is looking.
    waiting_for: Option<String>,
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
    /// Who wrote it, if that's someone else.
    writer: Option<String>,
    text: String,
    files: Vec<Sent>,
}

/// The chat as this person may see it. What a nano asks someone else, and why something of theirs
/// failed, is only for them.
pub async fn load(nano: &Nano, viewer: impl Into<Person>) -> laravel::Result<Chat> {
    let viewer = viewer.into();
    let runner = laravel::resolve::<Runner>().await?;

    // Read before the conversation, so a message that's added to it in between is in both and can
    // be left out here. The other way around, it would be in neither...
    let unfinished = runs::unfinished(vec![nano.id]).await?;
    let held = runs::held(nano).await?;
    let transcript = Transcript::load(nano).await?;
    let read = transcript.run_ids();
    let waiting = unfinished.iter().find(|run| run.status == RunStatus::Waiting);
    let is_theirs = |run: &Run| Person::from(run) == viewer;
    let questions = match waiting {
        Some(run) if is_theirs(run) => Some(approvals::questions(nano, run, transcript.pending_approvals()).await?),
        _ => None,
    };

    let working = waiting.is_none() && !unfinished.is_empty();
    let asks_other = waiting.filter(|run| !is_theirs(run)).map(|run| run.id);

    // Held messages are older than any that still wait for their turn...
    let unread: Vec<Run> = held
        .into_iter()
        .chain(unfinished)
        // Nobody wrote a routine's message, so it only shows once there's work to go with it...
        .filter(|run| run.trigger != Trigger::Routine)
        .filter(|run| !run.prompt_saved && !read.contains(&run.id))
        .collect();
    let mut files = files_of(&read, &unread).await?;

    let mut run_ids = transcript.every_run();
    run_ids.extend(unread.iter().map(|run| run.id));
    run_ids.extend(asks_other);

    let latest = Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .filter(Run::status.ne(RunStatus::Steered))
        .order_by(Run::id.desc())
        .first()
        .await?;
    run_ids.extend(latest.as_ref().map(|run| run.id));

    let writers = people::writers(&run_ids).await?;
    let other = |run_id: u64| -> Option<String> {
        let writer: &Writer = writers.get(&run_id)?;

        (writer.person_id != viewer.id()).then(|| writer.name.clone())
    };

    Ok(Chat {
        approvals_in: transcript.latest_reply(),
        waiting_for: asks_other.and_then(other),
        entries: transcript.entries(nano, viewer, &writers, &files).await?,
        approval_offer: questions.as_deref().and_then(approvals::offer),
        approvals: questions.unwrap_or_default(),
        working,
        queued: unread
            .into_iter()
            .map(|run| Queued {
                id: run.id,
                writer: other(run.id),
                text: run.prompt,
                files: files.remove(&run.id).unwrap_or_default(),
            })
            .collect(),
        draft: runner.draft(nano.id).seen_by(viewer),
        error: latest.and_then(|run| {
            let other = other(run.id);
            why_it_failed(run, other)
        }),
    })
}

/// The reason can say something about their account, so `other` people's isn't told.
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

/// The files each message came with, by run.
async fn files_of(read: &[u64], unread: &[Run]) -> laravel::Result<HashMap<u64, Vec<Sent>>> {
    let run_ids = read.iter().copied().chain(unread.iter().map(|run| run.id));
    let mut files: HashMap<u64, Vec<Sent>> = HashMap::new();

    for upload in uploads::of_runs(run_ids.collect()).await? {
        files.entry(upload.run_id).or_default().push(Sent::from(&upload));
    }

    Ok(files)
}
