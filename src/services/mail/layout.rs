//! Whether someone who has a signed mail could change how it's read.
//!
//! How a mail's text is written down isn't said in the text, but in three lines before it: its type,
//! with the character set and the line between its parts, how it's encoded, and whether it's a file.
//! Large providers leave them unsigned. With another line between its parts, words that someone was
//! only quoted with become the whole mail, and nothing about the signature is wrong.
//!
//! So an unsigned one only counts if the text itself, which is always signed, leaves no other way to
//! read it. What's checked here never goes by what those lines say, except to refuse more.

use std::collections::HashSet;
use std::time::Instant;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use mail_parser::{Encoding, Message, MessagePart};

use super::message::{MAX_HTML, MAX_TEXT, READ_HTML_FOR};
use crate::services::page_text;

pub(super) const TYPE: &str = "Content-Type";
pub(super) const ENCODING: &str = "Content-Transfer-Encoding";
pub(super) const DISPOSITION: &str = "Content-Disposition";

/// How many lines that could stand between parts are looked at in plain text.
const MAX_DASHED: usize = 1_000;

/// For each of the three lines, whether the mail can only be read in one way without it.
#[derive(Debug)]
pub(super) struct Layout {
    without_type: bool,
    without_encoding: bool,
    without_disposition: bool,
}

impl Layout {
    pub(super) fn of(message: &Message, body: &[u8]) -> Self {
        let root = message.root_part();

        if root.is_multipart() {
            return Self {
                without_type: is_between(&root, body) && has_one_reading(&root),
                // These mean nothing for a mail in parts, and nothing here reads them...
                without_encoding: true,
                without_disposition: true,
            };
        }

        Self {
            without_type: is_plain(&root, body),
            without_encoding: root.is_text() && root.encoding() == Encoding::None && !looks_encoded(body),
            without_disposition: root.is_text()
                && root.content_disposition().is_none()
                && root.attachment_name().is_none(),
        }
    }

    /// `is_signed` says it of a line by its name. One that isn't there may be signed too, and then
    /// nobody can add it.
    pub(super) fn is_certain(&self, is_signed: impl Fn(&str) -> bool) -> bool {
        (self.without_type || is_signed(TYPE))
            && (self.without_encoding || is_signed(ENCODING))
            && (self.without_disposition || is_signed(DISPOSITION))
    }
}

/// Whether the text begins and ends with the line between its parts, as all common programs write it.
/// Then no other one fits, whatever is quoted in it.
fn is_between(root: &MessagePart, body: &[u8]) -> bool {
    let Some(first) = body
        .strip_prefix(b"--")
        .and_then(|body| Some(&body[..body.windows(2).take(200).position(|end| end == b"\r\n")?]))
    else {
        return false;
    };
    let mut end = body;

    while let Some(shorter) = end.strip_suffix(b"\r\n") {
        end = shorter;
    }

    !first.is_empty()
        && root.boundary().is_some_and(|boundary| boundary.as_bytes() == first)
        && end
            .strip_suffix(b"--")
            .and_then(|end| end.strip_suffix(first))
            .is_some_and(|end| end.ends_with(b"\r\n--"))
}

/// Whether it reads the same as `mixed`, `alternative` and `related`, or can only be `alternative`.
fn has_one_reading(root: &MessagePart) -> bool {
    let is = |subtype| root.is_content_type("multipart", subtype);

    if !(is("mixed") || is("alternative") || is("related")) {
        return false;
    }

    // In a digest, a part without a type is a whole mail...
    if root.children().any(|part| part.content_type().is_none()) {
        return false;
    }

    has_one_shown(root) || is("alternative") && are_two_versions(root)
}

/// Whether at most the first part is there to be read, and the others are files. Then it doesn't
/// matter whether they go together or are versions of each other.
fn has_one_shown(part: &MessagePart) -> bool {
    let is_even = |part: &MessagePart| {
        !is_multipart(part)
            || part.is_content_type("multipart", "alternative")
            || (part.is_content_type("multipart", "mixed") || part.is_content_type("multipart", "related"))
                && has_one_shown(part)
    };

    part.children()
        .enumerate()
        .all(|(at, part)| !is_shown(&part) || at == 0 && is_even(&part))
}

fn is_shown(part: &MessagePart) -> bool {
    let is_file = part
        .content_disposition()
        .is_some_and(|kind| kind.ctype().eq_ignore_ascii_case("attachment"));

    is_multipart(part) || is_words(part) && !is_file
}

fn is_multipart(part: &MessagePart) -> bool {
    part.is_multipart()
        || part
            .content_type()
            .is_some_and(|kind| kind.ctype().eq_ignore_ascii_case("multipart"))
}

fn is_words(part: &MessagePart) -> bool {
    part.content_type().is_none() || part.is_content_type("text", "plain") || part.is_content_type("text", "html")
}

/// Whether it's plain text and then the same as HTML. If they were two texts to be read one after the
/// other, calling them two versions would hide the second one. So all its words must be in the first.
fn are_two_versions(root: &MessagePart) -> bool {
    let is_bare = |part: &MessagePart, subtype| {
        part.is_content_type("text", subtype)
            && part.is_text()
            && part.content_disposition().is_none()
            && part.attachment_name().is_none()
    };
    let mut parts = root.children();
    let (Some(plain), Some(second), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    // Pictures go with the HTML...
    let html = if second.is_multipart() && second.is_content_type("multipart", "related") && has_one_shown(&second) {
        second.children().next()
    } else {
        Some(second)
    };
    let Some(html) = html.filter(|html| is_bare(html, "html") && is_bare(&plain, "plain")) else {
        return false;
    };
    let (Some(plain), Some(html)) = (plain.text_prefix_bytes(MAX_HTML), html.text_prefix_bytes(MAX_HTML)) else {
        return false;
    };

    // One that was cut isn't known to its end...
    if html.len() > MAX_HTML - 4 {
        return false;
    }

    page_text::read_words(&html, Instant::now() + READ_HTML_FOR).is_some_and(|html| {
        let mut plain = words(&plain);
        words(&html).all(|word| plain.any(|other| is_same(word, other)))
    })
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|char: char| !char.is_alphanumeric())
        .filter(|word| !word.is_empty())
}

fn is_same(one: &str, other: &str) -> bool {
    one.chars()
        .flat_map(char::to_lowercase)
        .eq(other.chars().flat_map(char::to_lowercase))
}

/// Whether it's read exactly as it's written, and nothing in it looks like parts, HTML or a file.
fn is_plain(root: &MessagePart, body: &[u8]) -> bool {
    let is_type = root.content_type().is_none() || root.is_content_type("text", "plain");
    let Some(read) = root.text_prefix_bytes(MAX_TEXT + 4).filter(|_| is_type) else {
        return false;
    };
    let is_whole = body.trim_ascii_end().len() <= read.len() || read.len() > MAX_TEXT;

    body.starts_with(read.as_bytes())
        && is_whole
        && std::str::from_utf8(body).is_ok()
        // Other character sets switch with these...
        && !body
            .iter()
            .any(|byte| byte.is_ascii_control() && !matches!(byte, b'\t' | b'\r' | b'\n'))
        && !is_known_file(body)
        && !has_tags(body)
        && !has_parts(body)
}

/// Whether it begins like a whole mail, an invitation or a contact, which are sent as they are, and
/// have someone else's words.
fn is_known_file(body: &[u8]) -> bool {
    const FIRST: [&str; 13] = [
        "arc-seal",
        "begin",
        "date",
        "delivered-to",
        "dkim-signature",
        "from",
        "message-id",
        "mime-version",
        "received",
        "reply-to",
        "return-path",
        "subject",
        "to",
    ];
    let body = body.trim_ascii_start();
    let name = body.iter().take(20).position(|byte| *byte == b':');

    name.and_then(|name| body.get(..name)).is_some_and(|name| {
        FIRST
            .iter()
            .any(|first| name.trim_ascii_end().eq_ignore_ascii_case(first.as_bytes()))
    })
}

/// Whether a `<` begins something that HTML would leave out. An address or a link in angle brackets
/// doesn't count.
fn has_tags(body: &[u8]) -> bool {
    body.split(|byte| *byte == b'<').skip(1).any(|rest| {
        let rest = rest.strip_prefix(b"/").unwrap_or(rest);
        let name = rest
            .iter()
            .take_while(|byte| byte.is_ascii_alphanumeric() || **byte == b'-')
            .count();

        match rest.first() {
            Some(b'!' | b'?') => true,
            Some(first) if first.is_ascii_alphabetic() => rest
                .get(name)
                .is_some_and(|next| next.is_ascii_whitespace() || matches!(next, b'>' | b'/')),
            _ => false,
        }
    })
}

/// Whether two of its lines could be the first and the last one between parts.
fn has_parts(body: &[u8]) -> bool {
    let mut seen: HashSet<&[u8]> = HashSet::new();
    let mut lines = body.split(|byte| *byte == b'\n').map(<[u8]>::trim_ascii_end).peekable();

    while let Some(line) = lines.next() {
        if !line.starts_with(b"--") || line.len() == 2 {
            continue;
        }

        let is_last = line.strip_suffix(b"--").is_some_and(|first| seen.contains(first));
        let has_head = lines
            .peek()
            .and_then(|next| next.get(..8))
            .is_some_and(|start| start.eq_ignore_ascii_case(b"content-"));

        if is_last || has_head || seen.len() == MAX_DASHED {
            return true;
        }

        seen.insert(line);
    }

    false
}

/// Whether it could be text in base64 or quoted-printable that no longer says so.
fn looks_encoded(body: &[u8]) -> bool {
    let mut signs = 0;
    let is_quoted = body
        .iter()
        .enumerate()
        .filter(|(_, byte)| **byte == b'=')
        .all(|(at, _)| {
            signs += 1;

            match body.get(at + 1..).unwrap_or_default() {
                [] => true,
                [one, two, ..] if one.is_ascii_hexdigit() && two.is_ascii_hexdigit() => true,
                rest => matches!(
                    rest.iter().find(|byte| !matches!(byte, b' ' | b'\t')),
                    Some(b'\r' | b'\n')
                ),
            }
        });

    if signs > 0 && is_quoted {
        return true;
    }

    // One word can be base64 too, so a short one also has to make sense...
    let is_base64 = |byte: &u8| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/' | b'=' | b'\r' | b'\n');

    if !body.iter().all(is_base64) {
        return false;
    }

    let packed: Vec<u8> = body
        .iter()
        .filter(|byte| !byte.is_ascii_whitespace())
        .take(80)
        .copied()
        .collect();

    packed.len() == 80
        || STANDARD
            .decode(&packed)
            .is_ok_and(|text| !text.is_empty() && std::str::from_utf8(&text).is_ok())
}
