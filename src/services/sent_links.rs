//! Finds the links in what connected apps answered. That's a stranger's text in any form: JSON, JSON in a text of
//! JSON, Markdown or plain words.

use std::sync::LazyLock;

use percent_encoding::percent_decode_str;
use regex::Regex;

use crate::services::api::unescape;

/// How often JSON can be inside a text in JSON for a link in it to be found.
const MAX_LEVELS: usize = 3;

/// How much of what ends a link may belong to the text around it, as in `(see https://a.test/b).`
const MAX_AROUND: usize = 4;

static LINK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"^https?://[^\s"<>`\\\p{Cc}]+$"#).expect("the pattern is valid"));

/// Whether a text has exactly this address in it, and not only as a part of a longer one. Otherwise a nano could
/// choose where it goes by how much it leaves out.
pub fn has_link(text: &str, address: &str) -> bool {
    LINK.is_match(address)
        && each_level(text).any(|text| {
            // HTML and XML write `&` like this, also between the parts of a link...
            stands_in(&text, address) || text.contains("&amp;") && stands_in(&text.replace("&amp;", "&"), address)
        })
}

/// Whether a text names this address in any way, also without its start or with its letters written differently.
/// What repeats a link may put a dot after it or encode it.
pub fn mentions(text: &str, address: &str) -> bool {
    let bare = address.split_once("://").map_or(address, |(_, rest)| rest);
    let bare = loosely(bare.split('#').next().unwrap_or(bare));
    let bare = bare.trim_end_matches(|c: char| is_around(c) || c == '/' || c.is_whitespace());

    each_level(text).any(|text| loosely(&text).contains(bare))
}

fn stands_in(text: &str, address: &str) -> bool {
    text.match_indices(address).any(|(at, _)| {
        let (before, rest) = (&text[..at], &text[at + address.len()..]);
        let end = rest.find(ends_link).unwrap_or(rest.len());
        let (rest, after) = rest.split_at(end);
        let opening = before.chars().next_back();
        let closing = opening.and_then(closing);
        let is_inside = before
            .rsplit(ends_link)
            .next()
            .is_some_and(|start| start.contains("http://") || start.contains("https://"));

        // Something escaped comes next, so it goes on once that is read...
        if after.starts_with('\\') || is_inside && closing.is_none() {
            return false;
        }

        let is_closed = closing.is_some_and(|closing| rest.starts_with(closing) && !address.contains(closing));

        is_closed || rest.chars().count() <= MAX_AROUND && rest.chars().all(is_around)
    })
}

fn ends_link(c: char) -> bool {
    c.is_whitespace() || c.is_control() || r#""<>`\"#.contains(c)
}

/// What ends a link after this, as in `[a](https://a.test/b)[c](https://a.test/d)`, a row of a CSV or `<link|name>`.
fn closing(opening: char) -> Option<char> {
    Some(match opening {
        '(' => ')',
        '[' => ']',
        '<' => '|',
        '\'' | '|' | ',' | ';' => opening,
        _ => return None,
    })
}

/// Whether it can come after a link without being a part of it.
fn is_around(c: char) -> bool {
    ".,;:!?)]}*_|'".contains(c) || !c.is_ascii() && !c.is_alphanumeric()
}

fn loosely(text: &str) -> String {
    let text = text.replace("&amp;", "&").replace('+', " ");

    percent_decode_str(&text).decode_utf8_lossy().to_lowercase()
}

/// The text, and what it says with its escapes read, one level at a time.
fn each_level(text: &str) -> impl Iterator<Item = String> {
    let first = Some(text.to_owned());

    std::iter::successors(first, |text| text.contains('\\').then(|| unescape(text))).take(MAX_LEVELS + 1)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const LINK: &str = "https://files.test/a%20b.pdf?sig=x%2Fy&for=3600";

    #[test]
    fn a_link_is_found_however_an_answer_has_it() {
        let inside = json!({ "data": { "file": { "s3url": LINK, "name": "a b.pdf" } } }).to_string();

        for text in [
            LINK.to_owned(),
            format!("invoice.pdf: {LINK}"),
            format!("Get it [here]({LINK})."),
            format!("It's at <{LINK}>, for an hour."),
            format!("{{'url': '{LINK}','name':'b'}}"),
            inside.clone(),
            json!({ "content": inside }).to_string(),
            inside.replace('/', "\\/").replace('&', "\\u0026"),
            json!({ "text": format!("First\n{LINK}\nthen") }).to_string(),
            format!("[a](https://a.test/b)[b]({LINK})[c](https://a.test/c)"),
            format!("name,link,kind\ninvoice.pdf,{LINK},pdf"),
            format!("|https://a.test/b|{LINK}|"),
            format!("<{LINK}|invoice.pdf>"),
            format!("“{LINK}”"),
            LINK.replace('&', "&amp;"),
        ] {
            assert!(has_link(&text, LINK), "{text}");
        }
    }

    #[test]
    fn a_part_of_a_link_is_none() {
        let escaped = json!({ "url": LINK }).to_string().replace('&', "\\u0026");

        for (text, address) in [
            (LINK, "https://files.test/"),
            (LINK, "https://files.test/a%20b.pdf"),
            (LINK, "https://files.test/a%20b.pdf?sig=x%2Fy"),
            (escaped.as_str(), "https://files.test/a%20b.pdf?sig=x%2Fy"),
            ("https://a.test/?to=https://b.test/c", "https://b.test/c"),
            ("https://a.test/b..........", "https://a.test/b"),
            ("https://a.test/b", "https://a.test/b?more=1"),
            ("nothing", "https://a.test/b"),
            ("https://a.test/b", ""),
            ("https://a.test/b", "a.test/b"),
            (",https://a.test/b,c,d,", "https://a.test/b,c"),
        ] {
            assert!(!has_link(text, address), "{address} in {text}");
        }
    }

    #[test]
    fn what_was_written_is_found_also_without_its_start() {
        let link = "https://a.test/?q=secret";

        assert!(mentions(r#"{"text":"https:\/\/a.test\/?q=secret"}"#, link));
        assert!(mentions(r#"{"host":"a.test/?q=secret"}"#, link));
        assert!(!mentions(r#"{"text":"secret"}"#, link));

        // An app may repeat it a little differently...
        for repeated in [
            "https://a.test/?q=my%20secret",
            "https://a.test/?q=my+secret.",
            "https://a.test/?q=my%20Secret#top",
        ] {
            assert!(
                mentions(r#"{"text":"https://A.test/?q=my secret"}"#, repeated),
                "{repeated}"
            );
        }
    }
}
