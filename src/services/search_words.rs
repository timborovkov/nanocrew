//! Whether the words of a search look like more than what they're looking for.

use std::net::Ipv4Addr;
use std::ops::Range;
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

/// Stands where something with a well-known shape was taken out.
const TAKEN: char = '¤';

/// Digits with nothing but a few spaces and signs between them.
static ROW: LazyLock<Regex> = LazyLock::new(|| pattern(r"[0-9¤]+(?:[^\p{L}0-9¤]{1,3}[0-9¤]+)*"));

static NUMBER: LazyLock<Regex> = LazyLock::new(|| pattern("[0-9]+|¤"));

/// Says whether what matched a shape really is one.
type Holds = fn(&str) -> bool;

/// Numbers people look things up by, each with what else has to be true of one.
static SHAPES: LazyLock<Vec<(Regex, Holds)>> = LazyLock::new(|| {
    let shapes: [(&str, Holds); 12] = [
        (r"(?i)\bCVE-(?:19|20)\d\d-\d{4,6}\b", |_| true),
        (r"(?i)\bKB\d{6,7}\b", |_| true),
        (r"(?i)\b0x[0-9a-f]{1,8}\b", |_| true),
        (r"(?i)\bRFCs?[\s-]*\d{3,4}(?:(?:[\s,/&]|and)+\d{3,4}\b)*", are_rfcs),
        (r"(?i)\barxiv[:\s]\s*\d{4}\.\d{4,5}(?:v\d{1,2})?\b", |_| true),
        (r"\b10\.\d{4,5}/[\w.()/:;-]{1,60}", is_doi),
        // The commit of a repository...
        (r"\b[0-9a-f]{40}\b", |commit| digits(commit).len() < 34),
        (r"\b97[89](?:[\s-]?\d){10}\b", is_isbn),
        (r"(?i)\bISBN(?:-10)?[:\s]\s*\d(?:[\s-]?\d){8}[\s-]?[\dx]\b", is_isbn),
        // Where something is on a map...
        (r"-?\b\d{1,2}\.\d{3,7}\s*[,;\s]\s*-?\d{1,3}\.\d{3,7}\b", |_| true),
        (r"\b\d{1,3}(?:\.\d{1,3}){3,}(?::\d{1,5}|/\d{1,2})?\b", is_ip_address),
        // The size of a picture or a screen, and a number that's written out...
        (
            r"\b\d{2,3}[02468]\s?[x×]\s?\d{2,3}[02468]\b|\b[1-9]\d{0,2}(?:,\d{3})+\b",
            |number| digits(number).len() < 13,
        ),
    ];

    shapes.map(|(shape, holds)| (pattern(shape), holds)).into()
});

/// How the keys of well-known services start.
static KNOWN_KEY: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\b(?:(?:gh[opsur]|github_pat|npm|hf|[spr]k|whsec|dop_v1|shpat)_|(?:sk|glpat|xox[abeoprs]|xapp)-|AKIA|ASIA|AIza|eyJ)[\w.-]*\s?[\w.-]{8,}",
    )
});

/// A mail address in words, such as "ada at example dot com". With a dot of its own, only when what's in
/// front looks like part of one, because people also work at booking.com.
static SPELLED: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?i)[\(\[\{<]\s*(?:at|ät)\s*[\)\]\}>]|\b(?:at|ät)\s+[\w-]+(?:\s+[\w-]+)?\s*[\(\[\{<]?\s*\b(?:dot|punkt)\b\s*[\)\]\}>]?\s*(?:[\w-]+\s+(?:dot|punkt)\s+)*(?:\p{L}{2,3}|info|mail|email)\b|[\w.]*[._\d][\w.]*\s+(?:at|ät)\s+[\w-]+(?:\.[\w-]+)*\.\p{L}{2,}\b",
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

    if query.chars().count() > MAX_CHARS
        || query.chars().any(char::is_control)
        || has_hidden(query)
        || query.contains(['@', '\u{ff20}', '\u{fe6b}'])
        || query.contains("://")
    {
        return true;
    }

    let (rest, taken) = without_shapes(query);
    let has_long_word = rest.split_whitespace().any(|word| {
        let length = word.chars().count();

        length > 60 || (length > 24 && word.contains(char::is_numeric))
    });

    has_long_word
        || has_personal_number(&rest, &taken)
        || (outside && (KNOWN_KEY.is_match(query) || has_random(query, &rest) || SPELLED.is_match(query)))
}

/// The words without dates and what else has a shape everyone knows, and how many digits each of the
/// others had.
fn without_shapes(query: &str) -> (String, Vec<usize>) {
    let plain: String = query
        .chars()
        .map(|c| plain_digit(if c == TAKEN { ' ' } else { c }))
        .collect();
    let plain = DATE.replace_all(&plain, "");
    let mut taken: Vec<Range<usize>> = Vec::new();

    for (shape, holds) in SHAPES.iter() {
        for found in shape.find_iter(&plain) {
            let is_phone = plain[..found.start()].ends_with('+');
            let is_free = taken
                .iter()
                .all(|other| found.end() <= other.start || found.start() >= other.end);

            if is_free && !is_phone && holds(found.as_str()) {
                taken.push(found.range());
            }
        }
    }

    taken.sort_by_key(|range| range.start);
    let mut rest = String::new();
    let mut at = 0;

    for range in &taken {
        rest.push_str(&plain[at..range.start]);
        rest.push(TAKEN);
        at = range.end;
    }

    rest.push_str(&plain[at..]);

    (
        rest,
        taken.into_iter().map(|range| digits(&plain[range]).len()).collect(),
    )
}

fn digits(text: &str) -> String {
    text.chars().filter(char::is_ascii_digit).collect()
}

fn is_ip_address(text: &str) -> bool {
    let address = text.split([':', '/']).next().unwrap_or_default();

    address.parse::<Ipv4Addr>().is_ok()
}

/// A few of them, or a row of ones that belong together. A card would be neither.
fn are_rfcs(text: &str) -> bool {
    let numbers: Vec<u32> = NUMBER
        .find_iter(text)
        .filter_map(|number| number.as_str().parse().ok())
        .collect();

    numbers.len() <= 3 || numbers.windows(2).all(|pair| pair[0].abs_diff(pair[1]) < 100)
}

/// The identifier of a paper. Publishers choose what comes after the slash, so it may have no phone or
/// card in it.
fn is_doi(text: &str) -> bool {
    let (_, name) = text.split_once('/').unwrap_or_default();

    NUMBER.find_iter(name).all(|number| number.len() <= 9) && !is_card(&digits(name))
}

/// Whether the last digit fits the others, as it does on every card.
fn is_card(digits: &str) -> bool {
    let sum: u32 = digits
        .bytes()
        .rev()
        .enumerate()
        .map(|(at, digit)| {
            let digit = u32::from(digit - b'0') * (1 + at as u32 % 2);
            digit / 10 + digit % 10
        })
        .sum();

    (13..=19).contains(&digits.len()) && sum.is_multiple_of(10)
}

/// Whether the last digit fits the others, as it does on every book.
fn is_isbn(text: &str) -> bool {
    let text = text.to_ascii_uppercase();
    let number = text.trim_start_matches("ISBN-10").trim_start_matches("ISBN");
    let values: Vec<u32> = number
        .chars()
        .filter_map(|c| if c == 'X' { Some(10) } else { c.to_digit(10) })
        .collect();
    let weigh = |weight: fn(u32) -> u32| -> u32 {
        let places = (0..).zip(&values);
        places.map(|(at, value)| weight(at) * value).sum()
    };

    match values.len() {
        10 => weigh(|at| 10 - at).is_multiple_of(11),
        13 => weigh(|at| 1 + at % 2 * 2).is_multiple_of(10),
        _ => false,
    }
}

/// Whether it has as many digits as a card, a phone or an ID, however they're grouped and in whichever
/// script. Years are fine, and so is what was taken out before.
fn has_personal_number(query: &str, taken: &[usize]) -> bool {
    let mut taken = taken.iter();
    let mut total = 0;

    for row in ROW.find_iter(query) {
        let (mut others, mut known, mut has_long) = (0, 0, false);

        for number in NUMBER.find_iter(row.as_str()).map(|number| number.as_str()) {
            if number.starts_with(TAKEN) {
                known += taken.next().copied().unwrap_or_default();
            } else if is_year(number) {
                known += number.len();
            } else {
                others += number.len();
                has_long |= number.len() > 6;
            }
        }

        // Beside this much else, what looks like a year or an address is likely part of it...
        let in_row = if others < 5 { others } else { others + known };
        total += in_row;

        if in_row > 8 || has_long {
            return true;
        }
    }

    total > 12
}

fn is_year(number: &str) -> bool {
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

/// Whether a word looks like nobody wrote it, or two words that one space made out of it. Letters and
/// digits in one long word can always be a key, even if it looks like a commit.
fn has_random(query: &str, rest: &str) -> bool {
    let has_mixed = query.split_whitespace().any(|word| {
        word.chars().count() >= KEY_CHARS
            && word.chars().all(char::is_alphanumeric)
            && word.contains(char::is_alphabetic)
            && word.contains(char::is_numeric)
    });
    let words: Vec<String> = rest
        .split_whitespace()
        .map(|word| word.chars().filter(|c| c.is_alphanumeric()).collect())
        .collect();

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
