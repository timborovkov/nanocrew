use std::cmp::Reverse;

use crate::services::telegram::format::Rich;

/// How long a message may be is 4,096 characters, with the signs that WhatsApp formats with.
const MOST_CHARS: usize = 4_096;

/// What fits in a message before those signs are added.
const MOST_UNITS: usize = 3_600;

/// Markdown as messages with WhatsApp's own signs, which are `*bold*`, `_italic_` and so on.
pub fn pieces(markdown: &str) -> Vec<String> {
    Rich::markdown(markdown)
        .split_at(MOST_UNITS)
        .iter()
        .map(|piece| {
            let marked = marked(piece);

            // So much formatting is no help to anyone...
            if marked.chars().count() > MOST_CHARS {
                piece.text()
            } else {
                marked
            }
        })
        .collect()
}

/// Something to put between two characters. What ends there comes first, the innermost before the others.
struct Sign {
    at: usize,
    starts: bool,
    length: usize,
    /// Which formatting it's from. Of two that are equally long, the inner one was read first.
    entity: usize,
    text: String,
}

fn marked(piece: &Rich) -> String {
    let units: Vec<u16> = piece.text().encode_utf16().collect();
    let mut signs = Vec::new();

    for (index, entity) in piece.entities().iter().enumerate() {
        let range = entity.range();
        let mut around = |from: usize, to: usize, start: &str, end: &str| {
            for (at, starts, text) in [(from, true, start), (to, false, end)] {
                signs.push(Sign {
                    at,
                    starts,
                    length: to - from,
                    entity: index,
                    text: text.to_owned(),
                });
            }
        };

        match entity.kind() {
            "pre" => around(range.start, range.end, "```", "```"),
            "text_link" => {
                let words = String::from_utf16_lossy(&units[range.clone()]);

                if let Some(url) = entity.url().filter(|url| *url != words.trim()) {
                    around(range.start, range.end, "", &format!(" ({url})"));
                }
            }
            kind => {
                let sign = match kind {
                    "bold" => "*",
                    "italic" => "_",
                    "strikethrough" => "~",
                    "code" => "`",
                    "blockquote" => "> ",
                    _ => continue,
                };

                // These only work within a line, and right next to a word...
                for (from, to) in lines(&units, range) {
                    around(from, to, sign, if kind == "blockquote" { "" } else { sign });
                }
            }
        }
    }

    signs.sort_by_key(|sign| {
        let size = (sign.length, sign.entity);

        (
            sign.at,
            sign.starts,
            if sign.starts {
                (Some(Reverse(size)), None)
            } else {
                (None, Some(size))
            },
        )
    });

    let mut text = String::with_capacity(units.len() + signs.len());
    let mut done = 0;

    for sign in signs {
        text.push_str(&String::from_utf16_lossy(&units[done..sign.at]));
        text.push_str(&sign.text);
        done = sign.at;
    }

    text.push_str(&String::from_utf16_lossy(&units[done..]));

    text
}

/// The lines in a range, without spaces around them.
fn lines(units: &[u16], range: std::ops::Range<usize>) -> Vec<(usize, usize)> {
    let is_word = |unit: &u16| !b" \t".iter().any(|space| *unit == u16::from(*space));
    let mut found = Vec::new();
    let mut from = range.start;

    for line in units[range].split(|unit| *unit == u16::from(b'\n')) {
        if let (Some(start), Some(end)) = (line.iter().position(is_word), line.iter().rposition(is_word)) {
            found.push((from + start, from + end + 1));
        }

        from += line.len() + 1;
    }

    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_gets_whatsapps_signs() {
        for (markdown, shown) in [
            ("**bold** and *italic* and ~~gone~~", "*bold* and _italic_ and ~gone~"),
            ("***both***", "_*both*_"),
            ("# Title\n\nText", "*Title*\n\nText"),
            ("Run `ls`:\n\n```sh\nls -l\n```", "Run `ls`:\n\n```ls -l```"),
            ("[this](https://a.test/x)", "this (https://a.test/x)"),
            ("<https://a.test/x>", "https://a.test/x"),
            ("**see [this](https://a.test)**", "*see this (https://a.test)*"),
            ("> one\n> two", "> one\n> two"),
            ("- a\n- b", "• a\n• b"),
            ("2 * 3 * 4", "2 * 3 * 4"),
        ] {
            assert_eq!(pieces(markdown), [shown], "{markdown}");
        }
    }

    #[test]
    fn long_answers_become_several_messages() {
        let long = "**Word** after word. ".repeat(600);
        let pieces = pieces(&long);

        assert!(pieces.len() >= 3);
        assert!(pieces.iter().all(|piece| piece.chars().count() <= MOST_CHARS));
        assert!(super::pieces("").is_empty());
    }
}
