//! How much a model can read, and about how much a request is.

use std::sync::LazyLock;

use laravel::ai::{ContentPart, Message, PendingStep, ProviderError, RateLimited, ToolDefinition, ToolOutput};
use regex::Regex;
use serde::{Deserialize, Serialize};

/// What a model can read when nobody says. Most that nanos can work with take at least that.
const USUAL_WINDOW: usize = 128_000;

/// How much of a window a chat may take before its older part is summed up, in hundredths, unless its person chose
/// something else. A chat should have room to go on, but all of it is paid for again in each step, and models get
/// worse at finding things in a very long one.
const AUTOMATIC: usize = 40;
const AUTOMATIC_LEAST: usize = 150_000;
const AUTOMATIC_MOST: usize = 300_000;

/// The least that a choice comes to. What goes along with a chat takes a good part of that, and with too little left,
/// it would be summed up again in every step.
const LEAST_CHOSEN: usize = 40_000;

/// The most of what a model can read that's ever used before that, in hundredths. It has to go on until then if
/// summing up fails once, so there's some more after it.
const FULL: usize = 80;
const FULLEST: usize = 95;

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

/// When the older part of a long chat is summed up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SumUpAt {
    #[default]
    Automatic,
    /// Of what the model can read.
    Percent(u32),
}

impl From<Option<u32>> for SumUpAt {
    fn from(percent: Option<u32>) -> Self {
        percent.map_or(Self::Automatic, Self::Percent)
    }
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
        self.window - self.answer()
    }

    /// How long a chat gets before its older part is summed up, with all that goes along.
    pub fn full(self, at: SumUpAt) -> usize {
        let wanted = match at {
            SumUpAt::Automatic => (self.window * AUTOMATIC / 100).clamp(AUTOMATIC_LEAST, AUTOMATIC_MOST),
            SumUpAt::Percent(percent) => (self.window * percent as usize / 100).max(LEAST_CHOSEN),
        };

        wanted.min(self.readable() * FULL / 100)
    }

    /// How long it may get while nobody can sum it up.
    pub fn fullest(self, at: SumUpAt) -> usize {
        self.full(at) * FULLEST / FULL
    }
}

/// About how many tokens a text is, for any model. Each cuts a text up in its own way, so this goes by words, as
/// they do: most short ones are one token, and longer ones a token for every four letters or so. Digits, IDs and
/// the letters of many scripts count one by one, as some models have nothing longer for them.
///
/// It decides when a chat gets shorter, so it's better a little too much than too little.
pub fn tokens(text: &str) -> usize {
    let mut whole = 0;
    // What only makes a token together with others, in sixteenths...
    let mut parts = 0_usize;

    for run in text.split_inclusive(is_sign) {
        let word = run.trim_end_matches(is_sign);

        whole += of_word(word);
        parts += run[word.len()..].chars().map(of_sign).sum::<usize>();
    }

    whole + parts.div_ceil(16)
}

fn is_sign(letter: char) -> bool {
    // Some accents come after their letter, and don't end the word...
    !letter.is_alphanumeric() && !matches!(letter, '\u{300}'..='\u{36f}')
}

/// In sixteenths of a token.
fn of_sign(sign: char) -> usize {
    match sign.len_utf8() {
        // One mostly belongs to the word after it...
        1 if sign == ' ' || sign == '\t' => 4,
        // Emojis are rarely one of their own...
        4 => 48,
        bytes => 7 * bytes,
    }
}

/// Letters and digits with nothing in between.
fn of_word(word: &str) -> usize {
    let digits = word.bytes().filter(u8::is_ascii_digit).count();

    if digits == word.len() {
        return digits;
    }

    // `7f3a` is part of an ID, and `sha256` a word and its number...
    let is_id = word
        .as_bytes()
        .windows(2)
        .any(|two| two[0].is_ascii_digit() && two[1].is_ascii_alphabetic());

    if is_id {
        return word.len() + 1;
    }

    let letters = word.trim_end_matches(|letter: char| letter.is_ascii_digit());
    // `lineHeight` is two words...
    let mut starts: Vec<_> = letters
        .char_indices()
        .zip(letters.chars().skip(1))
        .filter(|((_, one), next)| one.is_lowercase() && next.is_uppercase())
        .map(|((at, one), _)| at + one.len_utf8())
        .collect();
    starts.push(letters.len());

    let mut from = 0;
    let mut total = digits + usize::from(digits > 0);

    for to in starts {
        total += of_letters(&letters[from..to]);
        from = to;
    }

    total
}

/// A word, or a part of one that starts with a capital.
fn of_letters(letters: &str) -> usize {
    let mut whole = 0;
    // In sixteenths again...
    let mut parts = 0_usize;

    for letter in letters.chars() {
        match letter {
            '\0'..='\u{7f}' => parts += 4,
            // With accents, Greek, Cyrillic and Armenian...
            '\u{80}'..='\u{58f}' | '\u{1e00}'..='\u{1fff}' => parts += 9,
            _ => {
                whole += letter.len_utf16();
                parts += 4 * letter.len_utf16();
            }
        }
    }

    whole + parts.div_ceil(16)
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

        assert_eq!(tokens("lineHeight"), 3);
        assert_eq!(tokens("sha256"), 5);
        assert_eq!(tokens("🎉"), 3);
        assert_eq!(tokens(" "), 1);
        // An accent that comes after its letter doesn't end the word...
        assert_eq!(tokens("Vie\u{302}\u{323}t"), 3);
    }

    #[test]
    fn room_for_an_answer_is_set_aside() {
        let limits = |window, answer| Limits { window, answer };

        assert_eq!(limits(200_000, Some(64_000)).readable(), 168_000);
        assert_eq!(limits(200_000, Some(8_000)).readable(), 192_000);
        // A small one isn't used up by that...
        assert_eq!(limits(8_000, None).readable(), 6_000);
        assert_eq!(limits(200_000, None).asked_answer(), 16_000);
        assert_eq!(limits(200_000, Some(128_000)).asked_answer(), 32_000);
        assert_eq!(limits(200_000, Some(4_096)).asked_answer(), 4_096);
    }

    #[test]
    fn a_chat_is_summed_up_by_the_size_of_the_model() {
        let limits = |window| Limits { window, answer: None };

        for (window, automatic, at_half) in [
            (8_000, 4_800, 4_800),
            (128_000, 76_800, 64_000),
            (200_000, 134_400, 100_000),
            (400_000, 160_000, 200_000),
            (1_000_000, 300_000, 500_000),
            (2_000_000, 300_000, 1_000_000),
        ] {
            assert_eq!(limits(window).full(SumUpAt::Automatic), automatic, "{window}");
            assert_eq!(limits(window).full(SumUpAt::Percent(50)), at_half, "{window}");
        }

        // A small share of a small one would leave nothing for the chat...
        assert_eq!(limits(128_000).full(SumUpAt::Percent(20)), LEAST_CHOSEN);
        assert_eq!(
            limits(32_000).full(SumUpAt::Percent(20)),
            limits(32_000).full(SumUpAt::Automatic)
        );
        // There's always room left for an answer and for another try...
        assert_eq!(limits(128_000).full(SumUpAt::Percent(80)), 76_800);
        assert_eq!(limits(128_000).fullest(SumUpAt::Percent(80)), 91_200);
        assert_eq!(limits(1_000_000).fullest(SumUpAt::Automatic), 356_250);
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
