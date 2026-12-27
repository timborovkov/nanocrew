//! Which of the model's thinking goes back to it.
//!
//! Anthropic signs each thinking block over everything before it: the instructions, the tools and all
//! earlier messages. Its newest models refuse a whole request when one comes back after any of that
//! changed. Ours does change: memories and the list of skills move along with the latest message, tools
//! come and go, and the oldest messages drop out. The oldest thinking or all of it may be left out, but
//! never a block in between.
//! See <https://platform.claude.com/docs/en/build-with-claude/preserved-thinking/prefix-checks>.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use laravel::ai::{Event, Message, PendingStep, ReplayBlock, Role, ToolDefinition};
use tokio::sync::watch;

/// How long a step waits to hear about the last answer. It's usually known by then.
const PATIENCE: Duration = Duration::from_secs(1);

/// What one run knows about its thinking. It's gone after a restart or once the run waited, and then
/// the thinking so far isn't sent any more.
#[derive(Clone, Default)]
pub struct Thinking {
    sent: Arc<Mutex<Option<Sent>>>,
    heard: Arc<watch::Sender<Heard>>,
}

/// The last request, with the thinking that was in it.
struct Sent {
    instructions: Option<String>,
    tools: Vec<ToolDefinition>,
    messages: Vec<Message>,
}

/// The answer that's coming in, and the last whole one.
#[derive(Default)]
struct Heard {
    thoughts: usize,
    has_begun: bool,
    thought_late: bool,
    /// The thinking of the last answer, and whether all of it came before the rest.
    last: Option<(Vec<ReplayBlock>, bool)>,
}

impl Thinking {
    /// Follow an answer. The framework sends one back without its empty texts, so only thinking that came first
    /// surely follows what it did, and that's only known now.
    pub fn hear(&self, event: &Event<String>) {
        self.heard.send_modify(|heard| match event {
            Event::StepStart { .. } => {
                (heard.thoughts, heard.has_begun, heard.thought_late) = (0, false, false);
            }
            Event::TextStart { .. } | Event::ToolInputStart { .. } => heard.has_begun = true,
            Event::ReasoningStart { .. } => {
                heard.thoughts += 1;
                heard.thought_late |= heard.has_begun;
            }
            Event::StepFinish(step) => {
                // Hidden thinking is never announced, so there's no telling where that was...
                let thoughts = step.replay_blocks.iter().filter(|block| is_thinking(block)).count();
                let came_first = !heard.thought_late && heard.thoughts == thoughts;
                heard.last = Some((step.replay_blocks.clone(), came_first));
            }
            _ => {}
        });
    }

    /// Leave out all thinking that doesn't follow exactly what the model saw before it. Call this once
    /// a step's instructions, tools and messages are final. Only marks for caching may come after.
    ///
    /// Whatever the last request had was right then, so it still is if this one begins the same way. The
    /// answer to it comes next, and was given to exactly that. Otherwise everything goes, and what the
    /// model thinks from here on follows a request without it.
    pub async fn keep_valid(&self, step: PendingStep) -> PendingStep {
        let mut messages: Vec<_> = step.messages().iter().map(without_thinking).collect();
        let last = self.sent.lock().unwrap_or_else(PoisonError::into_inner).take();

        if let Some(last) = last.filter(|last| last.is_start_of(&step, &messages)) {
            let answer = last.messages.len();
            messages.splice(..answer, last.messages);

            if let Some(message) = step.messages().get(answer)
                && message.role == Role::Assistant
                && self.came_first(message).await
            {
                messages[answer] = message.clone();
            }
        }

        *self.sent.lock().unwrap_or_else(PoisonError::into_inner) = Some(Sent {
            instructions: step.instructions.clone(),
            tools: step.tools.clone(),
            messages: messages.clone(),
        });

        step.with_messages(messages)
    }

    /// Whether the thinking in the last answer is still where it was.
    async fn came_first(&self, answer: &Message) -> bool {
        if !answer.replay_blocks.iter().any(is_thinking) {
            return true;
        }

        let mut heard = self.heard.subscribe();
        let is_it = |heard: &Heard| {
            heard
                .last
                .as_ref()
                .is_some_and(|(blocks, _)| *blocks == answer.replay_blocks)
        };

        match tokio::time::timeout(PATIENCE, heard.wait_for(is_it)).await {
            Ok(Ok(heard)) => heard.last.as_ref().is_some_and(|(_, came_first)| *came_first),
            _ => false,
        }
    }
}

impl Sent {
    /// `messages` are the step's, without thinking.
    fn is_start_of(&self, step: &PendingStep, messages: &[Message]) -> bool {
        self.instructions == step.instructions
            && self.tools == step.tools
            && self.messages.len() <= messages.len()
            && self
                .messages
                .iter()
                .zip(messages)
                .all(|(sent, now)| without_thinking(sent) == *now)
    }
}

fn without_thinking(message: &Message) -> Message {
    let mut message = message.clone();
    message.replay_blocks.retain(|block| !is_thinking(block));

    message
}

/// Other providers keep something of their own there, which has to stay.
fn is_thinking(block: &ReplayBlock) -> bool {
    matches!(block.data["type"].as_str(), Some("thinking" | "redacted_thinking"))
}
