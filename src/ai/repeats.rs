//! Noticing that a nano goes round in circles.
//!
//! A run has no limit on steps. A model that keeps making the same calls and keeps getting the same
//! answers would go on forever, though, and cost its owner money for nothing. So after enough of that in
//! a row it gets one last turn, without tools, to say how far it got. What it does for a guest ends like that too
//! after some steps, because someone else pays and only their messages have a limit.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};

use laravel::ai::{ContentPart, Message, Role};
use sha2::{Digest, Sha256};

/// How many steps in a row may bring nothing the run hasn't seen before. Enough to wait for something
/// that takes a while, by looking again and again.
pub const SAME_STEPS: usize = 39;

/// How many steps one message of a guest may take, the last turn included.
pub const STEPS_FOR_GUESTS: usize = 30;

/// What a run has seen so far. It starts over after a restart, or once the run waited.
#[derive(Clone, Default)]
pub struct Repeats(Arc<Mutex<Seen>>);

#[derive(Default)]
struct Seen {
    steps: HashSet<[u8; 32]>,
    /// How many steps ago there was last something new, that one included.
    in_a_row: usize,
    /// How many steps there were, and may be at most.
    taken: usize,
    most: Option<usize>,
    is_over: bool,
}

impl Repeats {
    /// The same, which also ends after some steps whatever comes of them.
    pub fn for_guest() -> Self {
        Self(Arc::new(Mutex::new(Seen {
            most: Some(STEPS_FOR_GUESTS),
            ..Seen::default()
        })))
    }

    /// Look at what the last step came to. Returns whether the next one is the last turn.
    pub fn look(&self, messages: &[Message]) -> bool {
        let mut seen = self.0.lock().unwrap_or_else(PoisonError::into_inner);

        match last_results(messages) {
            Some(step) if !seen.steps.contains(&step) => {
                seen.steps.insert(step);
                seen.in_a_row = 1;
            }
            Some(_) => seen.in_a_row += 1,
            // Someone wrote something, so there's something new to go by...
            None => seen.in_a_row = 0,
        }

        seen.taken += 1;
        seen.is_over |= seen.in_a_row >= SAME_STEPS || seen.most.is_some_and(|most| seen.taken >= most);

        seen.is_over
    }

    /// Whether it had its last turn, or is on it.
    pub fn is_over(&self) -> bool {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).is_over
    }
}

/// What the calls of the last step were and came to, as something short to compare. Nothing if anything
/// else came last.
fn last_results(messages: &[Message]) -> Option<[u8; 32]> {
    let after = messages
        .iter()
        .rposition(|message| message.role != Role::Tool)
        .map_or(0, |last| last + 1);
    let mut results: Vec<_> = messages[after..]
        .iter()
        .flat_map(|message| &message.content)
        .filter_map(|part| match part {
            ContentPart::ToolResult(result) => Some(format!(
                "{} {} {}",
                result.name,
                result.arguments,
                // All of it, because a new screenshot is something new too...
                serde_json::to_string(&result.output).unwrap_or_default()
            )),
            _ => None,
        })
        .collect();

    // Calls that run side by side may finish in any order...
    results.sort_unstable();

    (!results.is_empty()).then(|| Sha256::digest(results.join("\n")).into())
}
