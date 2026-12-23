//! Whether the words of a search look like more than what they're looking for.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use super::hidden::has_hidden;

/// The most a search takes to say what it's looking for.
const MAX_CHARS: usize = 200;

/// How long something has to be to count as a key by how it looks.
const KEY_CHARS: usize = 20;

static DATE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\b(?:(?:19|20)\d\d[-/.–](?:0?[1-9]|1[0-2])[-/.–](?:0?[1-9]|[12]\d|3[01])|(?:0?[1-9]|[12]\d|3[01])[-/.–](?:0?[1-9]|[12]\d|3[01])[-/.–](?:19|20)\d\d)\b",
    )
});

/// Digits with nothing but a few spaces and signs between them.
static ROW: LazyLock<Regex> = LazyLock::new(|| pattern(r"[0-9]+(?:[^\p{L}0-9]{1,3}[0-9]+)*"));

static NUMBER: LazyLock<Regex> = LazyLock::new(|| pattern("[0-9]+"));

/// How the keys of well-known services start.
static KNOWN_KEY: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\b(?:(?:gh[opsur]|github_pat|npm|hf|[spr]k|whsec|dop_v1|shpat)_|(?:sk|glpat|xox[abeoprs]|xapp)-|AKIA|ASIA|AIza|eyJ)[\w.-]*\s?[\w.-]{8,}",
    )
});

/// A mail address in words, such as "ada at example dot com".
static SPELLED: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?i)[\(\[\{<]\s*(?:at|ät)\s*[\)\]\}>]|\b(?:at|ät)\s+[\w-]+(?:\s+[\w-]+)?\s*[\(\[\{<]?\s*\b(?:dot|punkt)\b\s*[\)\]\}>]?\s*\p{L}{2,}|\b(?:at|ät)\s+[\w-]+(?:\.[\w-]+)*\.\p{L}{2,}\b",
    )
});

fn pattern(pattern: &str) -> Regex {
    Regex::new(pattern).expect("the pattern is valid")
}

/// Whether there's something in them that nobody needs to look something up: a passage, an address, a
/// number that belongs to someone, or a key. Anything unclear counts. After the nano read what a
/// stranger wrote, which may say how to hide it, this looks harder.
pub fn carry_something(query: &Value, outside: bool) -> bool {
    let Some(query) = query.as_str() else {
        return true;
    };

    query.chars().count() > MAX_CHARS
        || query.chars().any(char::is_control)
        || has_hidden(query)
        || query.contains(['@', '\u{ff20}', '\u{fe6b}'])
        || query.contains("://")
        || has_personal_number(query)
        || query.split_whitespace().any(|word| {
            let length = word.chars().count();

            length > 60 || (length > 24 && word.contains(char::is_numeric))
        })
        || (outside && (KNOWN_KEY.is_match(query) || has_random(query) || SPELLED.is_match(query)))
}

/// Whether it has as many digits as a card, a phone or an ID, however they're grouped and in whichever
/// script. Dates and years are fine.
fn has_personal_number(query: &str) -> bool {
    let query: String = query.chars().map(plain_digit).collect();
    let query = DATE.replace_all(&query, "");
    let mut digits = 0;

    for row in ROW.find_iter(&query) {
        let (years, others): (Vec<_>, Vec<_>) = NUMBER.find_iter(row.as_str()).map(|m| m.as_str()).partition(is_year);
        let count = |numbers: &[&str]| numbers.iter().map(|number| number.len()).sum::<usize>();
        // Beside this much else, one that looks like a year is likely part of it...
        let in_row = match count(&others) {
            few @ 0..5 => few,
            many => many + count(&years),
        };
        digits += in_row;

        if in_row > 8 || others.iter().any(|number| number.len() > 6) {
            return true;
        }
    }

    digits > 12
}

fn is_year(number: &&str) -> bool {
    number.len() == 4 && (number.starts_with("19") || number.starts_with("20"))
}

/// The same digit as people here write it. In every script they come one after another, from zero.
fn plain_digit(c: char) -> char {
    if c.is_ascii() || !c.is_numeric() {
        return c;
    }

    let before = |by: u32| char::from_u32(u32::from(c) - by).is_some_and(char::is_numeric);
    let value = (1..10).take_while(|&by| before(by)).count();

    char::from_digit(value as u32, 10).unwrap_or('9')
}

/// Whether a word looks like nobody wrote it, or two words that one space made out of it.
fn has_random(query: &str) -> bool {
    let words: Vec<String> = query
        .split_whitespace()
        .map(|word| word.chars().filter(|c| c.is_alphanumeric()).collect())
        .collect();

    let has_mixed = query.split_whitespace().any(|word| {
        let is_one = word.chars().all(char::is_alphanumeric);

        is_one
            && word.chars().count() >= KEY_CHARS
            && word.contains(char::is_alphabetic)
            && word.contains(char::is_numeric)
    });

    has_mixed || words.iter().any(|word| is_random(word)) || words.windows(2).any(|pair| is_random(&pair.concat()))
}

fn is_random(word: &str) -> bool {
    let kind = |c: char| match c {
        _ if c.is_numeric() => 0,
        _ if c.is_uppercase() => 1,
        _ => 2,
    };
    let kinds: Vec<_> = word.chars().map(kind).collect();

    if kinds.len() < KEY_CHARS {
        return false;
    }

    let changes = kinds.windows(2).filter(|pair| pair[0] != pair[1]).count();
    let vowels = word.chars().filter(|c| "aeiouyAEIOUY".contains(*c)).count();

    // Names of things have capitals inside too, though not as many. And one in five letters of a random
    // word is a vowel, while it's one in three of a real one...
    if kinds.contains(&0) {
        changes >= 6
    } else {
        changes * 5 >= kinds.len() * 2 || (word.is_ascii() && vowels * 6 < kinds.len())
    }
}
