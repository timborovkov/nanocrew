//! Whether the words of a search look like more than what they're looking for.

use std::net::Ipv4Addr;
use std::sync::LazyLock;

use regex::{Match, Regex};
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
    let shapes: [(&str, Holds); 13] = [
        (r"(?i)\bCVE-(?:19|20)\d\d-\d{4,6}\b", |_| true),
        (r"(?i)\bKB\d{6,7}\b", |_| true),
        (r"(?i)\b0x[0-9a-f]{1,8}\b", |_| true),
        (
            r"(?i)\bRFCs?[\s-]*[1-9]\d{2,3}\b(?:(?:[\s,/&]|and)+[1-9]\d{2,3}\b)*",
            are_rfcs,
        ),
        (r"(?i)\barxiv[:\s]\s*\d{4}\.\d{4,5}(?:v\d{1,2})?\b", |_| true),
        (r"\b10\.\d{4,5}/[\w.()/:;-]+", is_doi),
        // The version of a browser or of Windows...
        (
            r"(?i)\b[1-9]\d{1,2}\.0\.\d{4,5}\.\d{1,5}\b|\b(?:windows(?:\s1[01])?(?:\sbuild)?|build)\s[12]\d{4}\.\d{1,5}\b",
            |_| true,
        ),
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

/// Shapes that often come several at a time.
static LISTED: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"(?i)^CVE-(?:19|20[0-3])",
        r"(?i)^KB",
        r"(?i)^RFC",
        r"^(?:[2-9]\d\d|\d{4})\s?[x×]\s?(?:[2-9]\d\d|\d{4})$",
    ]
    .map(pattern)
    .into()
});

/// How the names of papers look at the publishers that have many digits in them.
static PUBLISHED: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"^(?:s\d{5}-\d{3}-\d{4,5}-[\dxyz]|S\d{4}-\d{3}[\dX]\(\d\d\)\d{5}-[\dX]|[1-3]\d{6}\.[1-3]\d{6}|[A-Z]+\.(?:19|20)\d\d\.\d{6,7}|Phys[A-Za-z]+\.\d{1,3}\.\d{6}|j\.[a-z]+\.(?:19|20)\d\d\.\d\d\.\d{3}|(?i:arxiv)\.[0-2]\d(?:0[1-9]|1[0-2])\.\d{4,5}(?:v\d)?|annurev-[a-z]{2,15}-(?:0[1-9]|1[0-2])(?:[0-2]\d|3[01])\d\d-\d{6})[.;:]?$",
    )
});

/// How the keys of well-known services start.
static KNOWN_KEY: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\b(?:(?:gh[opsur]|github_pat|npm|hf|[spr]k|whsec|dop_v1|shpat)_|(?:sk|glpat|xox[abeoprs]|xapp)-|AKIA|ASIA|AIza|eyJ)[\w.-]*\s?[\w.-]{8,}",
    )
});

/// A mail address in words, such as "ada at example dot com". With a dot of its own, only when what's in
/// front looks like part of one, because people also work at booking.com. Nobody is looked up at a mail provider, though.
static SPELLED: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?i)[\(\[\{<]\s*(?:at|ät)\s*[\)\]\}>]|\b(?:at|ät)\s+[\w-]+(?:\s+[\w-]+)?\s*[\(\[\{<]?\s*\b(?:dot|punkt)\b\s*[\)\]\}>]?\s*(?:[\w-]+\s+(?:dot|punkt)\s+)*(?:\p{L}{2,3}|info|mail|email)\b|[\w.]*[._\d][\w.]*\s+(?:at|ät)\s+[\w-]+(?:\.[\w-]+)*\.\p{L}{2,}\b|\b(?:at|ät)\s+(?:(?:gmail|googlemail|outlook|hotmail|icloud|yahoo|gmx|proton|protonmail)\.\p{L}{2,}|web\.de)\b",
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

    let plain: String = query
        .chars()
        .map(|c| plain_digit(if c == TAKEN { ' ' } else { c }))
        .collect();
    let plain = DATE.replace_all(&plain, "");
    let shapes = shapes_in(&plain);
    let rest = without(&plain, &shapes);
    let is_long = |word: &str| {
        let length = word.chars().count();

        length > 60 || (length > 24 && word.contains(char::is_numeric))
    };

    plain.split_whitespace().any(|word| word.chars().count() > 60)
        || rest.split_whitespace().any(is_long)
        || has_personal_number(&rest, &shapes)
        || (outside
            && (KNOWN_KEY.is_match(query)
                || SPELLED.is_match(query)
                || has_random(query, &plain, &shapes)
                || could_be_one_number(&shapes)))
}

/// Everything with a shape everyone knows, in the order it comes.
fn shapes_in(text: &str) -> Vec<Match<'_>> {
    let mut shapes: Vec<Match<'_>> = Vec::new();

    for (shape, holds) in SHAPES.iter() {
        for found in shape.find_iter(text) {
            let is_phone = text[..found.start()].ends_with('+');
            let is_free = shapes
                .iter()
                .all(|other| found.end() <= other.start() || found.start() >= other.end());

            if is_free && !is_phone && holds(found.as_str()) {
                shapes.push(found);
            }
        }
    }

    shapes.sort_by_key(Match::start);

    shapes
}

fn without(text: &str, shapes: &[Match<'_>]) -> String {
    let mut rest = String::new();
    let mut at = 0;

    for shape in shapes {
        rest.push_str(&text[at..shape.start()]);
        rest.push(TAKEN);
        at = shape.end();
    }

    rest.push_str(&text[at..]);

    rest
}

/// Whether several shapes could be one number in parts. A few of the same kind are usually just a list.
fn could_be_one_number(shapes: &[Match<'_>]) -> bool {
    let is_list = |kind: &Regex| shapes.iter().all(|shape| kind.is_match(shape.as_str()));
    let total: usize = shapes.iter().map(|shape| digits(shape.as_str()).len()).sum();

    shapes.len() > 1 && total >= 12 && !LISTED.iter().any(is_list)
}

fn digits(text: &str) -> String {
    text.chars().filter(char::is_ascii_digit).collect()
}

fn is_ip_address(text: &str) -> bool {
    let address = text.split([':', '/']).next().unwrap_or_default();

    address.parse::<Ipv4Addr>().is_ok()
}

/// One, or a few of four digits, or a row of those that belong together. A phone or a card would be neither.
fn are_rfcs(text: &str) -> bool {
    let numbers: Vec<u32> = NUMBER
        .find_iter(text)
        .filter_map(|number| number.as_str().parse().ok())
        .collect();

    numbers.len() <= 1
        || (numbers.iter().all(|&number| number > 999)
            && (numbers.len() <= 3 || numbers.windows(2).all(|pair| pair[0].abs_diff(pair[1]) < 100)))
}

/// The identifier of a paper. Publishers choose what comes after the slash, so anything could be in it.
fn is_doi(text: &str) -> bool {
    let (_, name) = text.split_once('/').unwrap_or_default();
    let is_book = || {
        let name = name.trim_end_matches(['.', ';', ':']);
        let (number, chapter) = name.split_once('_').unwrap_or((name, ""));
        let is_number = |text: &str| text.chars().all(|c| c.is_ascii_digit() || c == '-');

        number.starts_with("97") && is_number(number) && is_isbn(number) && chapter.len() <= 3 && is_number(chapter)
    };

    PUBLISHED.is_match(name) || (name.len() <= 24 && !looks_random(name) && (digits(name).len() <= 8 || is_book()))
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
fn has_personal_number(query: &str, shapes: &[Match<'_>]) -> bool {
    let mut shapes = shapes.iter();
    let mut total = 0;

    for row in ROW.find_iter(query) {
        let (mut others, mut known, mut has_long) = (0, 0, false);

        for number in NUMBER.find_iter(row.as_str()).map(|number| number.as_str()) {
            if number.starts_with(TAKEN) {
                known += shapes.next().map_or(0, |shape| digits(shape.as_str()).len());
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
fn has_random(query: &str, plain: &str, shapes: &[Match<'_>]) -> bool {
    let has_mixed = query.split_whitespace().any(|word| {
        word.chars().count() >= KEY_CHARS
            && word.chars().all(char::is_alphanumeric)
            && word.contains(char::is_alphabetic)
            && word.contains(char::is_numeric)
    });
    // What's in the name of a paper could be part of a key...
    let fixed: Vec<_> = shapes
        .iter()
        .filter(|shape| {
            let (_, name) = shape.as_str().split_once('/').unwrap_or_default();

            name.is_empty() || PUBLISHED.is_match(name)
        })
        .copied()
        .collect();
    let words: Vec<String> = without(plain, &fixed)
        .split_whitespace()
        .map(|word| word.chars().filter(|c| c.is_alphanumeric()).collect())
        .collect();

    has_mixed || words.iter().any(|word| is_random(word)) || words.windows(2).any(|pair| is_random(&pair.concat()))
}

/// Whether part of an address looks like nobody wrote it. A title has numbers of its own between its
/// words, while a key has them inside.
pub fn looks_random(text: &str) -> bool {
    let runs = || text.split(|c: char| !c.is_alphanumeric()).filter(|run| !run.is_empty());
    let mixed = runs()
        .filter(|run| run.contains(char::is_alphabetic) && run.contains(char::is_numeric))
        .count();

    runs().any(is_random) || (mixed * 2 > runs().count() && is_random(&runs().collect::<String>()))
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
