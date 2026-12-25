//! Whether a mail's plain text says the same as its HTML.
//!
//! Mail programs write both from the same words, but mark a few things in the plain one that HTML has
//! other ways for: `*bold*`, `> ` before a quote, `- ` or `1. ` before what's in a list, and a link's
//! target after its words, as in `[words](target)` too. Only those may be there in addition, and only where
//! they say nothing new: a link or a picture has to be somewhere in the HTML, and a number has to count.
//! It never goes the other way: nothing in the HTML may be missing in the plain text, because nobody would
//! see it.

use laravel::http::client::reqwest::Url;

/// The longest link or description of a picture that counts as one.
const MAX_LONG: usize = 2_100;

/// `html` is what `page_text::read_plainly` makes of `source`.
pub(super) fn say_the_same(plain: &str, html: &str, source: &str) -> bool {
    // Links are written with it there...
    let source = without_comments(source).replace("&amp;", "&");
    let mut wanted = pieces(html).peekable();

    for piece in pieces(plain) {
        if wanted.next_if(|wanted| wanted.what == piece.what).is_none()
            && !(piece.is_added && piece.what.is_known_to(&source))
        {
            return false;
        }
    }

    wanted.next().is_none()
}

struct Piece {
    what: What,
    /// Whether a program could have added it to words that don't have it.
    is_added: bool,
}

#[derive(PartialEq, Eq)]
enum What {
    /// In small letters.
    Word(String),
    Sign(char),
    /// Where it leads.
    Link(String),
    /// What it says about itself.
    Picture(String),
}

impl What {
    /// Whether HTML has this link or picture as a whole. Marks aren't there, and say nothing.
    fn is_known_to(&self, source: &str) -> bool {
        let whole = match self {
            Self::Word(_) | Self::Sign(_) => return true,
            Self::Link(to) if !is_link(to) => return false,
            Self::Link(to) => to.strip_suffix('/').unwrap_or(to),
            Self::Picture(says) => says,
        };

        !whole.is_empty()
            && source.match_indices(whole).any(|(at, _)| {
                let is_end = |char: char| char.is_whitespace() || matches!(char, '"' | '\'' | '<' | '>');
                let after = &source[at + whole.len()..];
                let after = after.strip_prefix('/').unwrap_or(after);

                (after.is_empty() || after.starts_with(is_end)) && names_it(&source[..at])
            })
    }
}

/// Whether what comes next in HTML is a link, or a picture's address or description.
fn names_it(before: &str) -> bool {
    let before = before.strip_suffix("mailto:").unwrap_or(before);
    let before = before.strip_suffix("cid:").unwrap_or(before);
    let before = before.strip_suffix(['"', '\'']).unwrap_or(before);

    before
        .strip_suffix('=')
        .and_then(|before| before.rsplit(char::is_whitespace).next())
        .is_some_and(|name| {
            ["href", "src", "alt"]
                .iter()
                .any(|other| name.eq_ignore_ascii_case(other))
        })
}

fn without_comments(source: &str) -> String {
    let mut kept = String::with_capacity(source.len());
    let mut rest = source;

    while let Some((before, comment)) = rest.split_once("<!--") {
        kept.push_str(before);
        rest = comment.split_once("-->").map_or("", |(_, after)| after);
    }

    kept.push_str(rest);
    kept
}

fn is_link(to: &str) -> bool {
    to.starts_with("https://") || to.starts_with("http://") || to.contains('@') && !to.contains(':')
}

fn pieces(text: &str) -> impl Iterator<Item = Piece> {
    let mut at = 0;
    // Whether nothing but spaces and marks came before it in its line...
    let mut is_first = true;
    let mut is_after_number = false;
    // The last numbers of the lists it's in...
    let mut numbers: Vec<u32> = Vec::new();
    // Where the words of a link with brackets end, and where its target does...
    let mut link: Option<(usize, usize)> = None;

    std::iter::from_fn(move || {
        loop {
            let rest = &text[at..];
            let char = rest.chars().next()?;

            if char == '\n' {
                is_first = true;
                is_after_number = false;
            }

            if char.is_whitespace() || is_invisible(char) {
                at += char.len_utf8();
                continue;
            }

            if let Some((_, end)) = link.take_if(|(words, _)| *words == at) {
                let what = What::Link(target(&text[at + 2..end]));
                at = end + 1;

                return Some(Piece { what, is_added: true });
            }

            if char == '['
                && link.is_none()
                && let Some((words, end)) = bracketed_link(rest)
            {
                link = Some((at + words, at + end));
                at += 1;
                continue;
            }

            let (what, length) = read(rest, char);
            let before = text[..at].chars().next_back();
            let after = &rest[length..];
            let is_before_space = after.chars().next().is_none_or(char::is_whitespace);
            let mut is_mark = false;
            let mut is_number = false;
            let is_added = match &what {
                What::Link(_) | What::Picture(_) => true,
                What::Word(word) => {
                    is_number = is_first
                        && after
                            .strip_prefix(['.', ')'])
                            .is_some_and(|after| is_before_words(after) && counts(&mut numbers, word));
                    is_number
                }
                What::Sign('.' | ')') if is_after_number => is_before_space,
                What::Sign('>') if is_first => {
                    is_mark = true;
                    true
                }
                What::Sign('-' | '*' | '•' | '·') if is_first && is_before_space => is_before_words(after),
                // A line made of them...
                What::Sign('-' | '=' | '_' | '*') if is_ruler(&text[..at], rest) => true,
                What::Sign(char @ ('*' | '_' | '/')) if has_another(&text[..at], after, *char) => {
                    let is_word = |char: Option<char>| char.is_some_and(char::is_alphanumeric);
                    let is_gap = |char: Option<char>| char.is_none_or(char::is_whitespace);
                    let next = after.chars().next();

                    !(is_word(before) && is_word(next)) && !(is_gap(before) && is_gap(next))
                }
                _ => false,
            };

            is_first &= is_mark;
            is_after_number = is_number;
            at += length;

            return Some(Piece { what, is_added });
        }
    })
}

fn read(rest: &str, first: char) -> (What, usize) {
    // It stops at the next one that begins, so many of them take no longer than one...
    let long = |end: char| {
        let inside = rest.get(first.len_utf8()..)?;
        let (length, char) = inside
            .char_indices()
            .take(MAX_LONG)
            .find(|(_, char)| *char == end || *char == first)?;

        (char == end).then(|| (&inside[..length], length + 2))
    };

    if first == '<'
        && let Some((to, length)) = long('>')
        && !to.contains(char::is_whitespace)
        && to.contains([':', '@'])
    {
        return (What::Link(target(to)), length);
    }

    if first == '['
        && let Some((says, length)) = long(']')
    {
        if let Some(says) = says.strip_prefix("image:") {
            let says: Vec<_> = says.split_whitespace().collect();
            return (What::Picture(says.join(" ")), length);
        }

        if says.starts_with("cid:") && !says.contains(char::is_whitespace) {
            return (What::Picture(says.to_owned()), length);
        }
    }

    let word = rest.find(|char: char| !char.is_alphanumeric()).unwrap_or(rest.len());

    if word > 0 {
        (What::Word(rest[..word].to_lowercase()), word)
    } else {
        (What::Sign(first), first.len_utf8())
    }
}

/// In `[words](target)`, where the words end and where the target does.
fn bracketed_link(rest: &str) -> Option<(usize, usize)> {
    let is_other = |char: char| matches!(char, '[' | ']');
    let words = 1 + rest[1..rest.floor_char_boundary(MAX_LONG)].find(is_other)?;
    let to = rest[words..].strip_prefix("](")?;
    let end = to[..to.floor_char_boundary(MAX_LONG)].find(|char: char| char == ')' || char.is_whitespace())?;

    (is_link(&target(&to[..end])) && to[end..].starts_with(')')).then_some((words, words + 2 + end))
}

fn target(to: &str) -> String {
    let to = to.strip_prefix("mailto:").unwrap_or(to);

    Url::parse(to).map_or_else(|_| to.to_owned(), String::from)
}

/// Whether something else than a number comes next in its line. Before one, a mark could be a part of it.
fn is_before_words(after: &str) -> bool {
    let line = after.split('\n').next().unwrap_or_default();

    after.chars().next().is_none_or(char::is_whitespace)
        && !line.trim_start().starts_with(|char: char| char.is_numeric())
}

/// Whether a list goes on with this number, or a new one begins.
fn counts(numbers: &mut Vec<u32>, word: &str) -> bool {
    let Some(number) = word.parse::<u32>().ok().filter(|number| *number < 1_000) else {
        return false;
    };

    if number == 1 {
        numbers.push(1);
        return true;
    }

    // Lists within that one are over then...
    match numbers.iter().rposition(|last| last + 1 == number) {
        Some(at) => {
            numbers.truncate(at);
            numbers.push(number);
            true
        }
        None => false,
    }
}

/// Whether its line has nothing else than at least three of the same sign.
fn is_ruler(before: &str, rest: &str) -> bool {
    let start = before.rsplit('\n').next().unwrap_or_default();
    let start = start.trim_start_matches(|char: char| char == '>' || char.is_whitespace());
    let end = rest.split('\n').next().unwrap_or_default().trim_end();
    let sign = rest.chars().next();

    start.len() + end.len() >= 3 && start.chars().chain(end.chars()).all(|char| Some(char) == sign)
}

/// Whether the same sign is in its line once more. Both together are around words.
fn has_another(before: &str, after: &str, sign: char) -> bool {
    before
        .chars()
        .rev()
        .take_while(|char| *char != '\n')
        .any(|char| char == sign)
        || after.chars().take_while(|char| *char != '\n').any(|char| char == sign)
}

fn is_invisible(char: char) -> bool {
    matches!(char, '\u{ad}' | '\u{200b}'..='\u{200d}' | '\u{2060}' | '\u{feff}')
}
