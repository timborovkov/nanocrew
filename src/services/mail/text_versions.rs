//! Whether a mail's plain text says the same as its HTML.
//!
//! Mail programs write both from the same words, but mark a few things in the plain one that HTML has
//! other ways for: `*bold*`, `> ` before a quote, `- ` or `1. ` before what's in a list, and a link's
//! target after its words, as in `[words](target)` too. Only those may be there in addition. It never goes the other way: nothing in
//! the HTML may be missing in the plain text, because nobody would see it.

use laravel::http::client::reqwest::Url;

/// The longest link or description of a picture that counts as one.
const MAX_LONG: usize = 2_100;

/// `html` is what `page_text::read_plainly` makes of it.
pub(super) fn say_the_same(plain: &str, html: &str) -> bool {
    let mut wanted = pieces(html).peekable();

    for piece in pieces(plain) {
        if wanted.next_if(|wanted| wanted.what == piece.what).is_none() && !piece.is_added {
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

fn pieces(text: &str) -> impl Iterator<Item = Piece> {
    let mut at = 0;
    // Whether nothing but spaces and marks came before it in its line...
    let mut is_first = true;
    let mut is_after_number = false;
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
                    is_number = is_first && word.len() <= 3 && word.bytes().all(|byte| byte.is_ascii_digit());
                    is_number
                        && after.starts_with(['.', ')'])
                        && after[1..].chars().next().is_none_or(char::is_whitespace)
                }
                What::Sign('.' | ')') if is_after_number => is_before_space,
                What::Sign('>') if is_first => {
                    is_mark = true;
                    true
                }
                What::Sign('-' | '*' | '•' | '·') if is_first && is_before_space => true,
                // A line made of them...
                What::Sign(char @ ('-' | '=' | '_' | '*')) if is_in_row(&text[..at], after, *char) => true,
                What::Sign('*' | '_' | '/') => {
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
    let is_link = ["https://", "http://", "mailto:"]
        .iter()
        .any(|scheme| to.starts_with(scheme));

    (is_link && to[end..].starts_with(')')).then_some((words, words + 2 + end))
}

fn target(to: &str) -> String {
    let to = to.strip_prefix("mailto:").unwrap_or(to);

    Url::parse(to).map_or_else(|_| to.to_owned(), String::from)
}

/// Whether it's one of at least three that are next to each other.
fn is_in_row(before: &str, after: &str, sign: char) -> bool {
    let is = |char: Option<char>| char == Some(sign);
    let mut back = before.chars().rev();
    let mut ahead = after.chars();
    let (last, one_before) = (is(back.next()), is(back.next()));
    let (next, one_after) = (is(ahead.next()), is(ahead.next()));

    last && (one_before || next) || next && one_after
}

fn is_invisible(char: char) -> bool {
    matches!(char, '\u{ad}' | '\u{200b}'..='\u{200d}' | '\u{2060}' | '\u{feff}')
}
