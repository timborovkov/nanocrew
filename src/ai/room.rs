//! How much a model can read, and about how much a request is.
//!
//! The estimate and the ways providers say that a request is too long are adapted from Rakazo. See NOTICE.

use std::sync::LazyLock;

use laravel::ai::{ContentPart, Message, PendingStep, ProviderError, RateLimited, ToolDefinition, ToolOutput};
use regex::Regex;
use serde::{Deserialize, Serialize};

/// What a model can read when nobody says. Most that nanos can work with take at least that.
const USUAL_WINDOW: usize = 128_000;

/// The most of a window that's used, however large it is. All of it is paid for again in each step.
const MAX_WINDOW: usize = 400_000;

/// The longest answer to leave room for.
const MAX_ANSWER: usize = 32_000;

/// The longest answer to ask Anthropic for when nobody says what the model can do. All of its models do that.
const USUAL_ANSWER: u32 = 16_000;

/// What an image counts for. Its data is far longer than what a model makes of it.
const IMAGE: usize = 1_500;

/// The longest error worth reading.
const MAX_ERROR: usize = 16_384;

/// How much a model can read and write, in tokens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Limits {
    /// Everything it reads and its answer.
    pub window: usize,
    /// The longest answer it can give, if that's known.
    pub answer: Option<u32>,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            window: USUAL_WINDOW,
            answer: None,
        }
    }
}

impl Limits {
    /// How long an answer may be.
    pub fn answer(self) -> usize {
        let most = self.answer.map_or(MAX_ANSWER, |answer| answer as usize);

        most.min(MAX_ANSWER).min(self.window / 4)
    }

    /// The same as a limit for a provider that wants to be told one.
    pub fn asked_answer(self) -> u32 {
        let known = self.answer.unwrap_or(USUAL_ANSWER);

        known.min(u32::try_from(self.answer()).unwrap_or(USUAL_ANSWER))
    }

    /// What's left for everything it reads.
    pub fn readable(self) -> usize {
        self.window.min(MAX_WINDOW) - self.answer().min(self.window.min(MAX_WINDOW) / 4)
    }
}

/// About how many tokens a text is, for any model. It's right or a little too much for the least efficient
/// tokenizers: about 3.3 letters each, one for each digit and for each change within a word, as in IDs, and
/// more for other scripts.
pub fn tokens(text: &str) -> usize {
    #[derive(Clone, Copy, PartialEq)]
    enum Kind {
        Lower,
        Upper,
        Digit,
        Other,
    }

    // In hundredths, so it stays exact...
    let mut total = 0;
    let mut previous = Kind::Other;

    for letter in text.chars() {
        let kind = match letter {
            'a'..='z' => Kind::Lower,
            'A'..='Z' => Kind::Upper,
            '0'..='9' => Kind::Digit,
            _ => Kind::Other,
        };

        total += match (kind, letter) {
            (Kind::Digit, _) => 100,
            (Kind::Lower | Kind::Upper, _) => 30,
            (_, '!'..='~') => 40,
            (_, '\0'..='\u{7f}') => 30,
            (_, '\u{80}'..='\u{58f}') => 60,
            _ => 125 * letter.len_utf16(),
        };

        if matches!(
            (previous, kind),
            (Kind::Lower, Kind::Upper)
                | (Kind::Digit, Kind::Lower | Kind::Upper)
                | (Kind::Lower | Kind::Upper, Kind::Digit)
        ) {
            total += 100;
        }

        previous = kind;
    }

    // None makes more than one of each byte...
    total.div_ceil(100).min(text.len())
}

pub fn of_message(message: &Message) -> usize {
    let blocks: usize = message
        .replay_blocks
        .iter()
        // Claude's also have what the message says and calls, which is only sent once...
        .filter(|block| !matches!(block.data["type"].as_str(), Some("text" | "tool_use")))
        .map(|block| tokens(&block.data.to_string()))
        .sum();

    // Each one has something around it...
    8 + blocks + message.content.iter().map(of_part).sum::<usize>()
}

pub fn of_messages(messages: &[Message]) -> usize {
    messages.iter().map(of_message).sum()
}

fn of_part(part: &ContentPart) -> usize {
    match part {
        ContentPart::Text { text } | ContentPart::Reasoning { text, .. } => tokens(text),
        ContentPart::Attachment(_) => IMAGE,
        ContentPart::ToolCall(call) => tokens(&call.name) + tokens(&call.arguments.to_string()),
        ContentPart::ToolResult(result) => match &result.output {
            ToolOutput::Content(parts) => parts.iter().map(of_part).sum(),
            output => tokens(&output.as_text()),
        },
        ContentPart::ToolApprovalRequest { .. } | ContentPart::ToolApprovalResponse { .. } => 0,
    }
}

pub fn of_tools(tools: &[ToolDefinition]) -> usize {
    tools.iter().map(of_tool).sum()
}

pub fn of_tool(tool: &ToolDefinition) -> usize {
    match tool {
        ToolDefinition::Function {
            name,
            description,
            parameters,
            ..
        } => 8 + tokens(name) + tokens(description) + tokens(&parameters.to_string()),
        ToolDefinition::Provider(_) => 0,
    }
}

/// What goes along with the messages of a step.
pub fn around(step: &PendingStep) -> usize {
    step.instructions.as_deref().map_or(0, tokens) + of_tools(step.tools())
}

/// How providers say that a request is too long. Not every one has a code for it.
const TOO_LONG: [&str; 12] = [
    "prompt is too long",
    "input is too long",
    "context length",
    "context window",
    "context size",
    "context limit",
    "context_length_exceeded",
    "maximum prompt length",
    "input token count",
    "maximum number of tokens",
    "reduce the length of the messages",
    "request too large for",
];

/// How providers say what the model could have read.
static SAID: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        // OpenAI, vLLM, OpenRouter, SGLang, Together and LiteLLM...
        r"context length (?:is|of|\()? ?\(?(\d[\d,]*)",
        // Anthropic...
        r"\d+ tokens > (\d+) maximum",
        r"exceed context limit: [^>]{0,60}> (\d+)",
        // Gemini...
        r"maximum number of tokens allowed \(?(\d+)",
        // xAI...
        r"maximum prompt length is (\d+)",
        // llama.cpp...
        r#""?n_ctx"?\s*[:=]\s*(\d+)"#,
        r"available context size \((\d+)",
        // LM Studio...
        r"context length of only (\d+) tokens",
        // OpenAI, for someone who may only send so much at a time...
        r"limit (\d+), requested",
    ]
    .iter()
    .map(|said| Regex::new(said).expect("a pattern"))
    .collect()
});

/// A request that was more than a model can read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TooLong {
    /// How much it can, if its provider said so.
    pub window: Option<usize>,
}

impl TooLong {
    /// Read it from a provider's own error.
    pub fn read(error: &laravel::Error) -> Option<Self> {
        let (words, code) = if let Some(error) = error.downcast_ref::<ProviderError>() {
            // Those are about the key or the model...
            if matches!(error.status, Some(401 | 403 | 404)) {
                return None;
            }

            (&error.message, error.code.as_deref())
        } else {
            (&error.downcast_ref::<RateLimited>()?.message, None)
        };

        Self::said(words, code)
    }

    fn said(words: &str, code: Option<&str>) -> Option<Self> {
        if words.len() > MAX_ERROR {
            return None;
        }

        let words = words.to_ascii_lowercase();
        let is_one = code == Some("context_length_exceeded") || TOO_LONG.iter().any(|said| words.contains(said));

        is_one.then(|| Self {
            window: SAID
                .iter()
                .find_map(|said| said.captures(&words)?[1].replace(',', "").parse().ok())
                .filter(|window| *window >= 1_000),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_counts_for_about_what_models_make_of_it() {
        let prose = "The nano sorted all of the files and wrote the list to the desk. ".repeat(100);
        // Models make about 1,400 of it...
        assert!((1_400..2_200).contains(&tokens(&prose)), "{}", tokens(&prose));

        assert_eq!(tokens("2027"), 4);
        assert!(tokens("a8f3c2e91b") >= 9);
        assert_eq!(tokens(""), 0);
        assert!(tokens("東京都") >= 3 && tokens("東京都") <= 9);
    }

    #[test]
    fn room_for_an_answer_is_set_aside() {
        let limits = |window, answer| Limits { window, answer };

        assert_eq!(limits(200_000, Some(64_000)).readable(), 168_000);
        assert_eq!(limits(200_000, Some(8_000)).readable(), 192_000);
        // A small one isn't used up by that, and a huge one isn't used whole...
        assert_eq!(limits(8_000, None).readable(), 6_000);
        assert_eq!(limits(1_000_000, None).readable(), 368_000);
        assert_eq!(limits(200_000, None).asked_answer(), 16_000);
        assert_eq!(limits(200_000, Some(128_000)).asked_answer(), 32_000);
        assert_eq!(limits(200_000, Some(4_096)).asked_answer(), 4_096);
    }

    #[test]
    fn providers_say_what_was_too_long_in_their_own_words() {
        for (words, window) in [
            ("prompt is too long: 210000 tokens > 200000 maximum", Some(200_000)),
            (
                "input length and `max_tokens` exceed context limit: 190000 + 20000 > 200000, decrease input length",
                Some(200_000),
            ),
            (
                "This model's maximum context length is 128,000 tokens. However, your messages resulted in 130000 tokens.",
                Some(128_000),
            ),
            (
                "The input token count (1100000) exceeds the maximum number of tokens allowed (1048576).",
                Some(1_048_576),
            ),
            (
                "the request exceeds the available context size (4096 tokens), try increasing it",
                Some(4_096),
            ),
            (
                "This model's maximum prompt length is 131072 but the request contains 200000 tokens.",
                Some(131_072),
            ),
            (
                "Request too large for gpt-x on tokens per min (TPM): Limit 30000, Requested 41000.",
                Some(30_000),
            ),
            ("Your input exceeds the context window of this model.", None),
        ] {
            assert_eq!(TooLong::said(words, None), Some(TooLong { window }), "{words}");
        }

        assert_eq!(
            TooLong::said("no", Some("context_length_exceeded")),
            Some(TooLong { window: None })
        );

        for words in [
            "Rate limit reached for tokens per min",
            "image exceeds 5 MB maximum",
            "The model does not exist",
        ] {
            assert_eq!(TooLong::said(words, None), None, "{words}");
        }
    }

    #[test]
    fn a_wrong_key_is_never_about_length() {
        let error = ProviderError::new("connection-1", Some(401), "context window", false);

        assert_eq!(TooLong::read(&error.into()), None);
    }
}
