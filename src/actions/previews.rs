/// The words of a reply without its Markdown, for places with room for one line. It only knows
/// the common marks, and leaves anything else as it was written.
pub fn plain(text: &str) -> String {
    let lines = text.lines().map(without_line_mark).filter(|line| !is_only_marks(line));
    let words = lines.flat_map(str::split_whitespace).collect::<Vec<_>>().join(" ");

    without_links(&words)
        .replace('`', "")
        .replace("**", "")
        .replace("~~", "")
}

/// Drop what makes a line a heading, a quote or part of a list.
fn without_line_mark(line: &str) -> &str {
    let line = line.trim_start_matches(['>', ' ', '\t']);
    let heading = line.trim_start_matches('#');

    if heading.starts_with(' ') && line.len() - heading.len() <= 6 {
        return heading;
    }

    ["- [ ] ", "- [x] ", "- ", "* ", "+ "]
        .iter()
        .find_map(|mark| line.strip_prefix(mark))
        .unwrap_or(line)
}

/// A code fence, a dividing line, or the row under a table's heading.
fn is_only_marks(line: &str) -> bool {
    let line = line.trim();

    line.starts_with("```")
        || line.starts_with("~~~")
        || line.len() > 2 && line.chars().all(|char| "-=_*|: ".contains(char))
}

/// Keep only the words of `[words](address)`.
fn without_links(text: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut rest = text;

    while let Some((before, link)) = rest.split_once('[') {
        let parts = link.split_once("](").and_then(|(words, after)| {
            let (_, after) = after.split_once(')')?;

            (!words.contains('[')).then_some((words, after))
        });

        let Some((words, after)) = parts else {
            kept.push_str(before);
            kept.push('[');
            rest = link;
            continue;
        };

        kept.push_str(before.strip_suffix('!').unwrap_or(before));
        kept.push_str(words);
        rest = after;
    }

    kept + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_are_left_out() {
        for (written, words) in [
            (
                "## A short plan\n\nHere is **what** I `found`.",
                "A short plan Here is what I found.",
            ),
            ("- [x] Done\n- Next\n\n---\n> Quote", "Done Next Quote"),
            (
                "See [the docs](https://a.test/x) and ![a cat](https://a.test/c.png)!",
                "See the docs and a cat!",
            ),
            ("```js\nlet a = b[0];\n```", "let a = b[0];"),
            (
                "#1 in [brackets], 2 * 3 and snake_case",
                "#1 in [brackets], 2 * 3 and snake_case",
            ),
        ] {
            assert_eq!(plain(written), words);
        }
    }
}
