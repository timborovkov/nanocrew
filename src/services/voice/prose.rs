//! What someone hears of a reply: its words, without code, addresses or formatting.

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

/// The first piece is short, so the first sound comes soon.
const FIRST_CHARS: usize = 140;
/// Shorter than any model wants to hear at a time, so none refuses it.
const PIECE_CHARS: usize = 290;
/// About twenty minutes of listening.
const MAX_CHARS: usize = 20_000;
/// Read in place of code. Most languages have the same word for it.
const CODE: &str = "Code.";

/// A reply in pieces of one or more whole sentences, in the order to read them. None if there's nothing
/// to say, such as when it's only code.
pub fn pieces(markdown: &str) -> Vec<String> {
    let mut pieces: Vec<String> = Vec::new();
    let mut left = MAX_CHARS;

    for sentence in spoken(markdown).iter().flat_map(|block| sentences(block)) {
        for part in split_long(sentence) {
            let length = part.chars().count();

            if length > left {
                return pieces;
            }

            // And the space before the next one...
            left = left.saturating_sub(length + 1);

            let limit = if pieces.len() <= 1 { FIRST_CHARS } else { PIECE_CHARS };

            match pieces.last_mut() {
                Some(piece) if piece.chars().count() + length < limit => {
                    piece.push(' ');
                    piece.push_str(part);
                }
                _ => pieces.push(part.to_owned()),
            }
        }
    }

    pieces
}

/// The words of each paragraph, heading, list item and table cell.
fn spoken(markdown: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut words = String::new();
    // Inside code, pictures and raw HTML, which make no sense out loud...
    let mut skipped = 0_u32;

    for event in Parser::new_ext(
        markdown,
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS,
    ) {
        match event {
            Event::Start(Tag::CodeBlock(_) | Tag::Image { .. } | Tag::HtmlBlock | Tag::MetadataBlock(_)) => {
                skipped += 1
            }
            Event::End(TagEnd::CodeBlock) => {
                skipped -= 1;
                blocks.push(CODE.to_owned());
            }
            Event::End(TagEnd::Image | TagEnd::HtmlBlock | TagEnd::MetadataBlock(_)) => skipped -= 1,
            _ if skipped > 0 => {}
            Event::Text(text) | Event::Code(text) => words.push_str(&text),
            Event::SoftBreak | Event::HardBreak => words.push(' '),
            Event::Start(Tag::List(_) | Tag::Item)
            | Event::End(TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::Item | TagEnd::TableCell) => {
                finish(&mut words, &mut blocks);
            }
            _ => {}
        }
    }

    finish(&mut words, &mut blocks);

    if blocks.iter().all(|block| block == CODE) {
        blocks.clear();
    }

    blocks
}

fn finish(words: &mut String, blocks: &mut Vec<String>) {
    let mut block = words
        .split_whitespace()
        .map(without_address)
        .collect::<Vec<_>>()
        .join(" ")
        // Some models act on what's in these instead of reading it...
        .replace(['[', '<'], "(")
        .replace([']', '>'], ")");
    words.clear();

    if !block.chars().any(char::is_alphanumeric) {
        return;
    }

    // Otherwise a heading or a list runs together with what's after it...
    if block.ends_with(char::is_alphanumeric) {
        block.push('.');
    }

    blocks.push(block);
}

/// Only the site of an address, because nobody wants to hear the rest.
fn without_address(word: &str) -> &str {
    let start = word.find("https://").or_else(|| word.find("http://"));

    match start.and_then(|start| word[start..].split_once("://")) {
        Some((_, rest)) => rest
            .split(['/', '?', '#', ')', '"', ','])
            .next()
            .unwrap_or_default()
            .trim_start_matches("www."),
        None => word,
    }
}

/// Split where a sentence ends. A number or a short word before the full stop is part of a date or an
/// abbreviation more often than not.
fn sentences(text: &str) -> Vec<&str> {
    let mut found = Vec::new();
    let mut start = 0;

    for (index, space) in text.match_indices(' ') {
        let so_far = &text[start..index];
        let word = so_far.rsplit(' ').next().unwrap_or_default();
        let stem = word.trim_end_matches(['.', '!', '?', '…', ':', '"', '”', '“', ')', '’']);
        let ends = word.len() > stem.len() && !word.ends_with(')') || word.ends_with(".)");
        let is_short = word.ends_with('.') && (stem.chars().count() < 3 || stem.chars().all(|c| c.is_ascii_digit()));

        if ends && !is_short {
            found.push(so_far);
            start = index + space.len();
        }
    }

    found.push(&text[start..]);
    found.retain(|sentence| !sentence.trim().is_empty());

    found
}

/// Cut a sentence that's too long for one piece, at a comma if there is one.
fn split_long(sentence: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut rest = sentence.trim();

    while let Some((end, _)) = rest.char_indices().nth(PIECE_CHARS) {
        let head = &rest[..end];
        let cut = [", ", "; ", " "]
            .iter()
            .find_map(|mark| head.rfind(mark).filter(|cut| *cut > 0).map(|cut| cut + mark.len()))
            .unwrap_or(end);

        parts.push(rest[..cut].trim_end());
        rest = rest[cut..].trim_start();
    }

    if !rest.is_empty() {
        parts.push(rest);
    }

    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_words_are_read() {
        for (written, heard) in [
            ("## Plan\n\nHere is **what** I `found`.", "Plan. Here is what I found."),
            (
                "- Oat milk\n- Basil, 2 pots\n  - fresh",
                "Oat milk. Basil, 2 pots. fresh.",
            ),
            (
                "See [the docs](https://a.test/x) or https://www.shop.test/a?b=c now.",
                "See the docs or shop.test now.",
            ),
            (
                "Run this:\n\n```sh\nrm -rf /\n```\n\nThen ![a cat](x.png) wait.",
                "Run this: Code. Then wait.",
            ),
            (
                "| Shop | Price |\n| - | - |\n| Hall | 1.95 |",
                "Shop. Price. Hall. 1.95.",
            ),
            ("[laugh] Hi", "(laugh) Hi."),
        ] {
            assert_eq!(pieces(written).join(" "), heard);
        }

        for nothing in ["", "```\ncode\n```", "---", "👍", "<b></b>"] {
            assert!(pieces(nothing).is_empty(), "{nothing}");
        }
    }

    #[test]
    fn pieces_are_whole_sentences_and_the_first_is_short() {
        let text = "Am 24. Dezember kostet es z. B. 1.95 Euro. ".repeat(20);
        let pieces = pieces(&text);

        assert!(pieces[0].chars().count() <= FIRST_CHARS);
        assert!(pieces.iter().all(|piece| piece.chars().count() <= PIECE_CHARS));
        assert!(
            pieces
                .iter()
                .all(|piece| piece.starts_with("Am 24.") && piece.ends_with("Euro.")),
            "{pieces:?}"
        );
        assert_eq!(pieces.join(" "), text.trim());
    }

    #[test]
    fn a_sentence_without_an_end_is_cut() {
        for text in ["ä".repeat(1_000), "Wort ".repeat(300), "eins, zwei ".repeat(100)] {
            let pieces = pieces(&text);

            assert!(pieces.len() > 2);
            assert!(pieces.iter().all(|piece| piece.chars().count() <= PIECE_CHARS));
        }

        assert!(pieces(&"Again and again. ".repeat(5_000)).join(" ").len() <= MAX_CHARS);
    }
}
