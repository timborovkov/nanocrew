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
use mail_parser::{Encoding, Message, MessagePart, PartId};

use super::message::{MAX_READ, READ_HTML_FOR};
use super::{quoted, text_versions};
use crate::services::page_text;

pub(super) const TYPE: &str = "Content-Type";
pub(super) const ENCODING: &str = "Content-Transfer-Encoding";
pub(super) const DISPOSITION: &str = "Content-Disposition";

/// How many lines that could stand between parts are looked at in plain text.
const MAX_DASHED: usize = 1_000;

/// What common programs write for old ones before the first part.
const NOTES: [&[u8]; 2] = [
    b"This is a multi-part message in MIME format.\r\n",
    b"This is a multipart message in MIME format.\r\n",
];

/// For each of the three lines, whether the mail can only be read in one way without it.
#[derive(Debug)]
pub(super) struct Layout {
    pub(super) is_in_parts: bool,
    without_type: bool,
    without_encoding: bool,
    without_disposition: bool,
}

/// Whether a mail has the same words twice, one after the other: as plain text and as HTML.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Versions {
    None,
    /// This part says again what the one before it said.
    Same(PartId),
    /// They look like two versions, but say different things.
    Different,
}

impl Versions {
    pub(super) fn of(message: &Message) -> Self {
        two_versions(&message.root_part()).map_or(Self::None, |(plain, html)| {
            if have_same_words(&plain, &html) {
                Self::Same(html.id())
            } else {
                Self::Different
            }
        })
    }
}

impl Layout {
    pub(super) fn of(message: &Message, body: &[u8], versions: Versions) -> Self {
        let root = message.root_part();

        if root.is_multipart() {
            return Self {
                is_in_parts: true,
                without_type: is_between(&root, body) && has_one_reading(&root, versions),
                // These mean nothing for a mail in parts, and nothing here reads them...
                without_encoding: true,
                without_disposition: true,
            };
        }

        // Without a sign it means nothing that it's said to be quoted-printable...
        let decoded = match root.encoding() {
            Encoding::QuotedPrintable if body.contains(&b'=') => quoted::certain_text(body),
            _ => None,
        };
        let is_written_plainly = match root.encoding() {
            Encoding::None => true,
            Encoding::QuotedPrintable => !body.contains(&b'='),
            Encoding::Base64 => false,
        };

        Self {
            is_in_parts: false,
            without_type: is_plain(&root, decoded.as_deref().map_or(body, str::as_bytes)),
            without_encoding: root.is_text()
                && (decoded.is_some() && !has_parts(body) || is_written_plainly && !looks_encoded(body)),
            // Being shown within the mail is what happens without it too...
            without_disposition: root.is_text()
                && root
                    .content_disposition()
                    .is_none_or(|kind| kind.ctype().eq_ignore_ascii_case("inline"))
                && root.attachment_name().is_none(),
        }
    }

    /// The same mail with other spaces has to be as certain.
    pub(super) fn keep_if_also(&mut self, other: &Self) {
        self.without_type &= other.without_type;
        self.without_encoding &= other.without_encoding;
        self.without_disposition &= other.without_disposition;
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
/// Then no other one fits, whatever is quoted in it. Some have a note for old programs before that,
/// which nobody gets to see.
fn is_between(root: &MessagePart, body: &[u8]) -> bool {
    let body = NOTES
        .iter()
        .find_map(|note| body.strip_prefix(*note))
        .map_or(body, |body| body.strip_prefix(b"\r\n").unwrap_or(body));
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

/// Whether calling its parts something else could hide one of them. As `mixed` all of them are shown,
/// and two versions of the same words only once. If those differ, it may have been a mail that shows only
/// one of them.
fn has_one_reading(root: &MessagePart, versions: Versions) -> bool {
    let is = |subtype| root.is_content_type("multipart", subtype);

    // In a digest, a part without a type is a whole mail...
    root.children().all(|part| part.content_type().is_some())
        && (is("mixed") && versions != Versions::Different
            || (is("alternative") || is("related")) && has_one_shown(root)
            || is("alternative") && matches!(versions, Versions::Same(_)) && root.children().count() == 2)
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

/// Its first part and the next one that's shown, if they're plain text and HTML.
fn two_versions<'m>(root: &MessagePart<'m>) -> Option<(MessagePart<'m>, MessagePart<'m>)> {
    let is_bare = |part: &MessagePart, subtype| {
        part.is_content_type("text", subtype)
            && part.is_text()
            && part.content_disposition().is_none()
            && part.attachment_name().is_none()
    };
    let is_other_version = |part: &MessagePart| {
        !is_shown(part)
            && part
                .content_type()
                .is_some_and(|kind| kind.ctype().eq_ignore_ascii_case("text"))
            && part.content_disposition().is_none()
    };
    let mut parts = root.children();
    let plain = parts.next().filter(|part| is_bare(part, "plain"))?;
    // Some put one for other programs in between...
    let second = parts.find(|part| !is_other_version(part))?;
    // Pictures go with the HTML...
    let html = if second.is_multipart() && second.is_content_type("multipart", "related") && has_one_shown(&second) {
        second.children().next()?
    } else {
        second
    };

    is_bare(&html, "html").then_some((plain, html))
}

/// If they were two texts to be read one after the other, calling them two versions would hide the second
/// one. So both must say the same.
fn have_same_words(plain: &MessagePart, html: &MessagePart) -> bool {
    let (Some(plain), Some(html)) = (plain.text_prefix_bytes(MAX_READ), html.text_prefix_bytes(MAX_READ)) else {
        return false;
    };

    // One that was cut isn't known to its end...
    plain.len().max(html.len()) <= MAX_READ - 4
        && page_text::read_plainly(&html, Instant::now() + READ_HTML_FOR)
            .is_some_and(|text| text_versions::say_the_same(&plain, &text, &html))
}

/// Whether it's read exactly as this, and nothing in it looks like parts, HTML or a file.
fn is_plain(root: &MessagePart, body: &[u8]) -> bool {
    let is_type = root.content_type().is_none() || root.is_content_type("text", "plain");
    let Some(read) = root.text_prefix_bytes(MAX_READ).filter(|_| is_type) else {
        return false;
    };
    let is_whole = body.trim_ascii_end().len() <= read.len() || read.len() > MAX_READ - 4;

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
