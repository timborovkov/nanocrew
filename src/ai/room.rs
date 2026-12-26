//! How much a model can read, and about how much a request is.

use laravel::ai::{ContentPart, Message, PendingStep, ProviderError, RateLimited, ToolDefinition, ToolOutput};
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

/// The longest piece of a word that counts as one token.
const PIECE: usize = 5;

/// From this length on, letters with a few digits among them are taken for an ID or a key.
const ID: usize = 8;

/// About how many tokens a text is, for any model. Each model cuts a text up in its own way, so this goes by how
/// it looks: words by their length, and everything that models have no whole words for by its characters. We
/// compared that with four tokenizers on our own guides, code, IDs and ten other languages. It's mostly a little
/// more than the one that makes the most of a text, and up to a quarter less for a few scripts, such as Korean.
pub fn tokens(text: &str) -> usize {
    let words: usize = text
        .split(|letter: char| !letter.is_ascii_alphanumeric())
        .map(of_word)
        .sum();
    let (mut signs, mut spaces, mut halves) = (0, 0_usize, 0_usize);

    for letter in text.chars().filter(|letter| !letter.is_ascii_alphanumeric()) {
        match (letter, letter.len_utf8()) {
            // One is part of the word after it, but a lot of them do add up...
            (' ' | '\t' | '\r', _) => spaces += 1,
            (_, 1 | 2) => signs += 1,
            (_, 3) => halves += 3,
            _ => signs += 4,
        }
    }

    words + signs + spaces.div_ceil(16) + halves.div_ceil(2)
}

/// Letters and digits with nothing in between.
fn of_word(word: &str) -> usize {
    let letters = word.as_bytes();

    let digits = letters.iter().filter(|letter| letter.is_ascii_digit()).count();

    if letters.len() >= ID && digits * 8 >= letters.len() {
        return letters.len();
    }

    // `lineHeight2` is a word, another one and a digit...
    letters
        .chunk_by(|one, next| one.is_ascii_alphabetic() && (next.is_ascii_lowercase() || is_upper(*one, *next)))
        .map(|piece| piece.len().div_ceil(PIECE))
        .sum()
}

fn is_upper(one: u8, next: u8) -> bool {
    one.is_ascii_uppercase() && next.is_ascii_uppercase()
}

pub fn of_message(message: &Message) -> usize {
    let blocks: usize = message
        .replay_blocks
        .iter()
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

/// Whether an error is about how much the model was given to read. Every provider has other words for that, and new
/// ones come along. So this looks for what they have in common: something that was sent, and that it was too much.
fn is_about_length(words: &[&str]) -> bool {
    let has = |word: &str| words.contains(&word);
    let next_to = |first: &[&str], then: &[&str]| {
        words
            .windows(2)
            .any(|two| first.contains(&two[0]) && then.contains(&two[1]))
    };
    let sent = ["prompt", "input", "request", "messages", "context"];
    let too_much = next_to(&["too"], &["long", "large", "many"]);
    let passes = has("exceed") || has("exceeds") || has("exceeded");
    let is_sent = sent.iter().any(|word| has(word));
    // Those who sent a lot in the last minute only have to wait...
    let is_rate = next_to(&["per"], &["min", "minute", "hour", "day"]);

    next_to(&["context"], &["length", "window", "size", "limit"])
        || next_to(&["prompt"], &["length"])
        || has("n_ctx")
        || (has("reduce") && has("length") && has("messages"))
        // An image or a name can be too long as well, so it has to say what was...
        || words
            .windows(4)
            .any(|four| ["prompt", "input"].contains(&four[0]) && four[1..] == ["is", "too", "long"])
        || (is_sent && (too_much || (passes && !is_rate)) && (has("token") || has("tokens")))
}

/// The most a model can read, going by an error. It comes after a `>`, or soon after a word for a limit.
fn limit_in(words: &[&str]) -> Option<usize> {
    let number = |word: &&str| word.parse::<usize>().ok().filter(|number| *number >= 1_000);

    if let Some(than) = words.iter().rposition(|word| *word == ">") {
        return words[than..].iter().find_map(number);
    }

    words
        .iter()
        .enumerate()
        .filter(|(_, word)| ["maximum", "limit", "length", "size", "n_ctx", "window"].contains(*word))
        .find_map(|(place, _)| words[place + 1..].iter().take(5).find_map(number))
}

/// The words, numbers and `>` of an error, in small letters.
fn words_of(error: &str) -> String {
    error
        .to_ascii_lowercase()
        // 128,000 is one number...
        .replace(',', "")
        .replace('>', " > ")
        .replace(|sign: char| !sign.is_ascii_alphanumeric() && !"_>".contains(sign), " ")
}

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

        let words = words_of(words);
        let words: Vec<&str> = words.split_whitespace().collect();
        let is_one = code == Some("context_length_exceeded") || is_about_length(&words);

        is_one.then(|| Self {
            window: limit_in(&words),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_counts_for_about_what_models_make_of_it() {
        // How many the tokenizer of an older Llama makes of each, which is one of those that make the most...
        for (text, most) in [
            ("Every nano has a job, a memory and a computer. ", 13),
            ("let folder = format!(\"{home}/files\");\n", 11),
            ("Die Miete für das Büro beträgt 950 Euro. ", 17),
        ] {
            let ours = tokens(&text.repeat(100));

            assert!((most * 80..most * 180).contains(&ours), "{ours} for {text}");
        }

        // Digits are often one each, and so is about every letter of a key...
        assert_eq!(tokens("2027"), 4);
        assert_eq!(tokens("9f86d081884c7d65"), 16);
        assert_eq!(tokens("lineHeight2"), 4);
        assert_eq!(tokens("東京"), 3);
        assert_eq!(tokens(""), 0);
        assert!(tokens(&" ".repeat(16_000)) >= 1_000);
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
            ("Input is too long for requested model.", None),
            ("Please reduce the length of the messages or completion.", None),
            ("{\"n_ctx\": 8192, \"n_prompt_tokens\": 9000}", Some(8_192)),
            (
                "Trying to keep the first 9000 tokens when context the overflows. However, the model is loaded with context \
              length of only 4096 tokens",
                Some(4_096),
            ),
        ] {
            assert_eq!(TooLong::said(words, None), Some(TooLong { window }), "{words}");
        }

        assert_eq!(
            TooLong::said("no", Some("context_length_exceeded")),
            Some(TooLong { window: None })
        );

        for words in [
            "Rate limit reached for tokens per min",
            "This request would exceed your organization's rate limit of 30,000 input tokens per minute.",
            "image exceeds 5 MB maximum",
            "The model does not exist",
            "Invalid 'input[3].name': string too long. Expected a string with maximum length 64",
            "Input image exceeds the size limit",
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
