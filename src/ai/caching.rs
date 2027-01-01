//! Asking a provider to keep the start of a conversation, so the next step doesn't pay for it again.
//!
//! Most providers do that by themselves. Anthropic only does where a request marks it: writing costs a
//! quarter more than reading everything afresh, and using it within five minutes costs a tenth or less.
//! So a single short answer costs slightly more, and from the second step or message on it's far cheaper.
//! See <https://platform.claude.com/docs/en/build-with-claude/prompt-caching>.
//!
//! Others keep it on single machines, and a key for each conversation has its requests end up at the same one. It's
//! only sent to those whose documentation says so (`fields_for`).

use hmac::{Hmac, KeyInit, Mac};
use laravel::ai::{Agent, Message, PendingPrompt, PendingStep, ProviderOptions, ReplayBlock, Role, middleware_fn};
use laravel::http::client::reqwest::Url;
use serde_json::{Value, json};
use sha2::Sha256;

use crate::models::Person;

/// How many earlier answers get a mark. This run looks for what the last one left at the first of
/// them, and leaves the second for the next one. A request can have four marks, and the others are for
/// the instructions with the tools, and for its end.
const MARKED_ANSWERS: usize = 2;

/// Plenty to tell conversations apart. Most don't say how long a key may be.
const KEY_BYTES: usize = 16;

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

/// Stays the same for one person in one conversation, also after a restart or once the older part is summed up:
/// the instructions and the nano's own tools before that are still what they were. It goes to another company, so nobody can
/// tell from it who or which install it's for. Never log it.
fn key(conversation_id: &str, person: Person) -> String {
    let config = laravel::config();
    let secret = config.app.key.as_deref().unwrap_or_default();
    let mut mac = Hmac::<Sha256>::new_from_slice(secret.as_bytes()).expect("a key of any length works");
    mac.update(format!("prompt-cache:{conversation_id}:{}", person.id()).as_bytes());

    mac.finalize().into_bytes()[..KEY_BYTES]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// What the provider at an address calls the key, if it takes one. Any other may refuse the whole request for a
/// field it doesn't know.
///
/// - <https://developers.openai.com/api/docs/guides/prompt-caching>
/// - <https://docs.x.ai/developers/advanced-api-usage/prompt-caching/maximizing-cache-hits>
/// - <https://docs.mistral.ai/studio-api/conversations/advanced/prompt-caching>
/// - <https://docs.fireworks.ai/guides/prompt-caching>
/// - <https://platform.moonshot.ai/docs/api/chat>, which is Kimi
/// - <https://docs.together.ai/docs/prompt-caching>
/// - <https://openrouter.ai/docs/guides/best-practices/prompt-caching>
fn fields_for(address: &str, model: &str) -> &'static [&'static str] {
    const TAKE_ONE: [&str; 8] = [
        "api.openai.com",
        "api.x.ai",
        "api.grok.com",
        "api.mistral.ai",
        "api.fireworks.ai",
        "api.moonshot.ai",
        "api.together.ai",
        "api.together.xyz",
    ];

    if is_at(address, "openrouter.ai") {
        // It goes by this to stay with one provider for each conversation, and hands OpenAI the other one...
        if model.starts_with("openai/") {
            &["session_id", "prompt_cache_key"]
        } else {
            &["session_id"]
        }
    } else if TAKE_ONE.into_iter().any(|known| is_at(address, known)) {
        &["prompt_cache_key"]
    } else {
        &[]
    }
}

/// Some have a host for each region, such as `eu.api.openai.com`.
fn is_at(address: &str, known: &str) -> bool {
    Url::parse(address)
        .ok()
        .as_ref()
        .and_then(Url::host_str)
        .and_then(|host| host.strip_suffix(known))
        .is_some_and(|region| region.is_empty() || region.ends_with('.'))
}

/// From GPT-6.2 on, OpenAI reads the `instructions` field after the whole conversation and never caches it. As a
/// developer message at the start they're cached, for older models too:
/// <https://developers.openai.com/api/docs/guides/prompt-caching#how-prefix-matching-works>.
pub(super) fn first_message(instructions: &str) -> Value {
    json!({
        "type": "message",
        "role": "developer",
        "content": [{ "type": "input_text", "text": instructions }],
    })
}

/// The framework only knows the field, but sends an answer's blocks from the provider on as they are.
fn with_instructions_first(mut step: PendingStep) -> PendingStep {
    let Some(instructions) = step.instructions.take().filter(|text| !text.is_empty()) else {
        return step;
    };
    let mut first = Message::assistant("");
    first.replay_blocks = vec![ReplayBlock::new(first_message(&instructions))];
    let messages = std::iter::once(first).chain(step.messages().iter().cloned()).collect();

    step.with_messages(messages)
}

/// Leave out thinking that a provider would have to look up by its ID. It only came whole with an answer that wasn't
/// kept, and what was kept before is gone after 30 days.
fn without_kept_thinking(step: PendingStep) -> PendingStep {
    let mut messages = step.messages().to_vec();

    for message in &mut messages {
        message
            .replay_blocks
            .retain(|block| block.data["type"] != "reasoning" || block.data["encrypted_content"].is_string());
    }

    step.with_messages(messages)
}

/// Where a request goes, and the name that its options go by.
pub struct Destination {
    pub options: String,
    pub address: String,
    pub model: String,
    /// Whether it's asked through OpenAI's newer API, which xAI has too.
    pub is_responses: bool,
}

/// They keep whole answers and what was asked for 30 days, unless a request says no. Each step sends all it needs,
/// so that's of no use here:
///
/// - <https://developers.openai.com/api/docs/guides/your-data>
/// - <https://docs.grok.com/developers/rest-api-reference/inference/responses>
const STORE: [&str; 3] = ["api.openai.com", "api.x.ai", "api.grok.com"];

impl Destination {
    /// Say which conversation of whose it is, if that helps there.
    pub fn name_conversation<A: Agent>(
        &self,
        prompt: PendingPrompt<A>,
        conversation_id: &str,
        person: Person,
    ) -> PendingPrompt<A> {
        fields_for(&self.address, &self.model)
            .iter()
            .fold(prompt, |prompt, field| {
                let key = json!(key(conversation_id, person));

                prompt.provider_options(ProviderOptions::new().set(&self.options, *field, key))
            })
    }

    /// Put the instructions where they're cached. This has to be the last thing that changes a step, or a trace
    /// wouldn't have them.
    pub fn instructions_first<A: Agent>(&self, prompt: PendingPrompt<A>) -> PendingPrompt<A> {
        if !(self.is_responses && is_at(&self.address, "api.openai.com")) {
            return prompt;
        }

        prompt.middleware(middleware_fn(|step, next| next.run(with_instructions_first(step))))
    }

    /// What a provider has to be told with every request, whatever it's for.
    pub fn tell<A: Agent>(&self, prompt: PendingPrompt<A>) -> PendingPrompt<A> {
        if self.is_responses && STORE.into_iter().any(|known| is_at(&self.address, known)) {
            return prompt
                .provider_options(ProviderOptions::new().set(&self.options, "store", json!(false)))
                .middleware(middleware_fn(|step, next| next.run(without_kept_thinking(step))));
        }

        let (field, value) = if is_at(&self.address, "api.deepseek.com") {
            // It refuses a request with tools that doesn't have all of its earlier thinking, which the framework
            // drops: <https://api-docs.deepseek.com/guides/thinking_mode>...
            ("thinking", json!({ "type": "disabled" }))
        } else {
            return prompt;
        };

        prompt.provider_options(ProviderOptions::new().set(&self.options, field, value))
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_who_says_so_gets_a_key() {
        const KEY: &[&str] = &["prompt_cache_key"];

        for (address, model, fields) in [
            ("https://api.openai.com/v1", "gpt-a", KEY),
            ("https://eu.api.openai.com/v1", "gpt-a", KEY),
            ("https://api.x.ai/v1", "grok-a", KEY),
            ("https://api.mistral.ai/v1", "mistral-a", KEY),
            ("https://api.fireworks.ai/inference/v1", "a", KEY),
            ("https://api.moonshot.ai/v1", "kimi-a", KEY),
            ("https://api.together.ai/v1", "a", KEY),
            ("https://api.together.xyz/v1", "a", KEY),
            ("https://openrouter.ai/api/v1", "google/gemini-a", &["session_id"]),
            (
                "https://openrouter.ai/api/v1",
                "openai/gpt-a",
                &["session_id", "prompt_cache_key"],
            ),
            ("https://api.openai.com.example.com/v1", "gpt-a", &[]),
            ("https://not-api.openai.com/v1", "gpt-a", &[]),
            ("https://notopenrouter.ai/v1", "openai/gpt-a", &[]),
            ("http://localhost:11434/v1", "openai/gpt-a", &[]),
            ("https://api.anthropic.com/v1", "claude-a", &[]),
            ("nowhere", "gpt-a", &[]),
        ] {
            assert_eq!(fields_for(address, model), fields, "{address} {model}");
        }
    }
}
