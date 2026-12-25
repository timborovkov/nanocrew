//! Carries the outside mark along when one nano's words reach another: a request, an answer, or a
//! message in a group.
//!
//! A chat is marked for as long as it shows a stranger's words or what came of them, and hands the
//! mark on with everything it says. If that were all, two nanos could keep each other marked forever.
//! So a mark says when the words were first read, which no repeat changes, and what a nano only heard
//! from others stops counting once that's long ago.

use std::collections::HashSet;

use laravel::model::update;
use laravel::time::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};

use crate::actions::transcripts::Transcript;
use crate::actions::unread_tools::{self, UnreadTool};
use crate::actions::{approvals, history, people, uploads};
use crate::models::{Nano, Run};

/// How long a nano hands on what it only heard from others, counted from when it was first read.
const REPEATS_FOR: SignedDuration = SignedDuration::from_hours(30 * 24);

/// What a nano's words may repeat, for whoever reads them next.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    /// When the newest of the outside content was first read, by whichever nano that was.
    outside_since: Option<Timestamp>,
    /// Connected tools that their owner hasn't looked at. These stop counting once they do.
    tools: Vec<UnreadTool>,
}

impl Mark {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// What a run's words may repeat. `nano` is loaded for the chat the run is in.
    pub async fn of(nano: &Nano, run: &Run) -> laravel::Result<Self> {
        let transcript = Transcript::load(nano).await?;
        let mut in_sight = approvals::runs_in_sight(nano, &transcript, None).get().await?;
        in_sight.extend(history::recent_runs(nano).await?);

        // It may have been marked since the caller loaded it...
        if !in_sight.iter().any(|seen| seen.id == run.id) {
            in_sight.push(Run::find_or_fail(run.id).await?);
        }

        let repeats_since = laravel::now().timestamp() - REPEATS_FOR;
        // Within one request the mark always follows, or it could be lost halfway...
        let same_request = |seen: &Run| seen.id == run.id || (!run.chain.is_empty() && seen.chain == run.chain);
        let counts = |seen: &&Run| {
            let was_given = !seen.repeats_outside && same_request(seen);

            seen.outside && (seen.read_outside() || was_given || seen.outside_since() >= repeats_since)
        };
        let files = uploads::of_runs(transcript.run_ids()).await?;
        let outside_since = transcript
            .outside_since()
            .into_iter()
            .chain(files.into_iter().map(|file| file.created_at))
            .chain(in_sight.iter().filter(counts).map(Run::outside_since))
            .chain(people::others_since(nano, run.into(), &transcript).await?)
            .max();

        let ids: HashSet<u64> = in_sight.iter().map(|seen| seen.id).collect();
        let same_request = in_sight.iter().filter(|seen| same_request(seen));
        let same_request = same_request.map(|seen| seen.id).collect();

        Ok(Self {
            outside_since,
            tools: unread_tools::in_sight(&ids, &same_request, repeats_since).await?,
        })
    }

    /// The same, along with what other words may repeat.
    pub fn and(mut self, other: Self) -> Self {
        self.outside_since = self.outside_since.max(other.outside_since);
        self.tools.extend(
            other
                .tools
                .into_iter()
                .filter(|tool| !self.tools.contains(tool))
                .collect::<Vec<_>>(),
        );

        self
    }

    /// The same, along with something from outside that was read then.
    pub fn and_since(mut self, at: Timestamp) -> Self {
        self.outside_since = self.outside_since.max(Some(at));

        self
    }

    /// For words that someone else wrote then, or had a nano write.
    pub fn since(at: Timestamp) -> Self {
        Self {
            outside_since: Some(at),
            tools: Vec::new(),
        }
    }
}

/// Mark a run whose message holds a marked nano's words. Do it in the transaction that adds the run,
/// or before the nano reads the words.
pub async fn give(run: &mut Run, mark: &Mark) -> laravel::Result<()> {
    unread_tools::pass_on(run, &mark.tools).await?;

    // What it read itself counts for longer than what it only heard...
    if mark.outside_since.is_none() || run.read_outside() {
        return Ok(());
    }

    let since = run.outside_at.max(mark.outside_since);

    update!(run {
        outside: true,
        repeats_outside: false,
        outside_at: since,
    })
    .await
}
