//! Asking a provider to keep the start of a conversation, so the next step doesn't pay for it again.
//!
//! Most providers do that by themselves. Anthropic only does where a request marks it: writing costs a
//! quarter more than reading everything afresh, and using it within five minutes costs a tenth or less.
//! So a single short answer costs slightly more, and from the second step or message on it's far cheaper.
//! See <https://platform.claude.com/docs/en/build-with-claude/prompt-caching>.

use laravel::ai::{Agent, Message, PendingPrompt, PendingStep, ProviderOptions, ReplayBlock, Role};
use serde_json::{Value, json};

/// How many earlier answers get a mark. This run looks for what the last one left at the first of
/// them, and leaves the second for the next one. A request can have four marks, and the others are for
/// the instructions with the tools, and for its end.
const MARKED_ANSWERS: usize = 2;

/// How a run's provider caches.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Caching {
    /// By itself, or not at all.
    #[default]
    Automatic,
    /// Where we put a mark.
    Marked,
    /// The same, but the framework only lets us ask OpenRouter for one at the end. This is the name its options go by.
    MarkedAtTheEnd(String),
}

fn mark() -> Value {
    json!({ "type": "ephemeral" })
}

fn at_the_end(name: &str) -> ProviderOptions {
    ProviderOptions::new().set(name, "cache_control", mark())
}

impl Caching {
    /// Mark the instructions, and the end of each request, which moves along with the conversation.
    pub fn ask<A: Agent>(&self, prompt: PendingPrompt<A>) -> PendingPrompt<A> {
        match self {
            Self::Automatic => prompt,
            Self::Marked => prompt
                .cache_instructions(true)
                .provider_options(at_the_end("anthropic")),
            // The memories are before this mark, so only the next step finds it, not the next message. A
            // chat with memories pays a little more for each single answer...
            Self::MarkedAtTheEnd(name) => prompt.provider_options(at_the_end(name)),
        }
    }

    /// Whether it has to be asked. Those providers also start over when a request suddenly forbids its
    /// tools, and their models tend to say nothing then.
    pub fn is_marked(&self) -> bool {
        *self != Self::Automatic
    }

    /// Mark the answers before the latest messages, for this step only. What comes after one changes
    /// between runs, because only the latest message has the memories with it.
    pub fn mark_answers(&self, step: PendingStep) -> PendingStep {
        if *self != Self::Marked {
            return step;
        }

        let mut messages = step.messages().to_vec();
        let mut end = messages.len();

        for _ in 0..MARKED_ANSWERS {
            let asked = messages[..end].iter().rposition(|message| message.role == Role::User);
            let answered = asked.and_then(|asked| messages[..asked].iter().rposition(says_something));

            let Some(answered) = answered else {
                break;
            };

            mark_text(&mut messages[answered], step.provider());
            end = answered;
        }

        step.with_messages(messages)
    }
}

fn says_something(message: &Message) -> bool {
    message.role == Role::Assistant && !message.text().trim().is_empty()
}

/// The framework can't mark a message, but it sends an answer's blocks from the provider on as they are, for as long
/// as they say what the message does. So the mark goes on the last of its texts there, which leaves the request the
/// same but for the mark. An answer from an older version, or one that changed, first gets such a block.
fn mark_text(message: &mut Message, provider: &str) {
    // Blocks from another provider would've been left out...
    if message.replay_provider.as_deref().is_some_and(|from| from != provider) {
        message.replay_blocks.clear();
    }
    message.replay_provider = None;

    let said = message.text();
    let blocks = &mut message.replay_blocks;
    let known: String = blocks
        .iter()
        .filter(|block| is_text(block))
        .filter_map(|block| block.data["text"].as_str())
        .collect();

    if known != said {
        // Where the framework would put it...
        let place = blocks.iter().position(is_text).unwrap_or(blocks.len());
        blocks.retain(|block| !is_text(block));
        blocks.insert(place, ReplayBlock::new(json!({ "type": "text", "text": said })));
    }

    if let Some(last) = blocks.iter_mut().rfind(|block| is_text(block)) {
        last.data["cache_control"] = mark();
    }
}

fn is_text(block: &ReplayBlock) -> bool {
    block.data["type"] == "text"
}
