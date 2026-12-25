use std::ops::Range;

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};
use serde::Serialize;

/// How long a message can be, counted the way Telegram does, in UTF-16 units.
pub const MOST_UNITS: usize = 4096;

/// Text with formatting beside it instead of in it. Nothing in the text can turn into formatting, so
/// there's nothing to escape.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rich {
    units: Vec<u16>,
    entities: Vec<Entity>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Entity {
    #[serde(rename = "type")]
    kind: &'static str,
    offset: usize,
    length: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    language: Option<String>,
}

impl Entity {
    pub const fn kind(&self) -> &'static str {
        self.kind
    }

    /// Where it is, in UTF-16 units.
    pub const fn range(&self) -> Range<usize> {
        self.offset..self.offset + self.length
    }

    pub fn url(&self) -> Option<&str> {
        self.url.as_deref()
    }
}

impl Rich {
    pub fn plain(text: &str) -> Self {
        let mut rich = Self::default();
        rich.push(text);

        rich
    }

    /// Read a reply. Models write Markdown.
    pub fn markdown(text: &str) -> Self {
        let options = Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS;
        let mut writer = Writer::default();

        for event in Parser::new_ext(text, options) {
            writer.write(event);
        }

        writer.rich
    }

    pub fn len(&self) -> usize {
        self.units.len()
    }

    pub fn is_empty(&self) -> bool {
        self.units.is_empty()
    }

    pub fn text(&self) -> String {
        String::from_utf16_lossy(&self.units)
    }

    pub fn entities(&self) -> &[Entity] {
        &self.entities
    }

    pub fn push(&mut self, text: &str) {
        self.units.extend(text.encode_utf16());
    }

    pub fn push_bold(&mut self, text: &str) {
        let start = self.len();
        self.push(text);
        self.mark("bold", start);
    }

    /// Text as it is. Telegram makes no links in it.
    pub fn push_code(&mut self, text: &str) {
        let start = self.len();
        self.push(text);
        self.mark("code", start);
    }

    /// Text as it is, in a box of its own.
    pub fn push_block(&mut self, text: &str) {
        let start = self.len();
        self.push(text);
        self.mark("pre", start);
    }

    pub fn append(&mut self, other: Self) {
        let start = self.len();

        self.units.extend(other.units);
        self.entities.extend(other.entities.into_iter().map(|entity| Entity {
            offset: entity.offset + start,
            ..entity
        }));
    }

    fn mark(&mut self, kind: &'static str, start: usize) {
        self.mark_with(kind, start, None, None);
    }

    fn mark_with(&mut self, kind: &'static str, start: usize, url: Option<String>, language: Option<String>) {
        if self.len() > start {
            self.entities.push(Entity {
                kind,
                offset: start,
                length: self.len() - start,
                url,
                language,
            });
        }
    }

    /// Cut it into messages that Telegram takes, where a reader would.
    pub fn split(&self) -> Vec<Self> {
        self.split_at(MOST_UNITS)
    }

    /// The same for messages of another length.
    pub fn split_at(&self, most: usize) -> Vec<Self> {
        let mut pieces = Vec::new();
        let mut start = self.skip_blank(0);

        while start < self.len() {
            let end = self.cut(start, most);
            let mut shown = end;

            while shown > start && is_blank(self.units[shown - 1]) {
                shown -= 1;
            }

            if shown > start {
                pieces.push(self.part(start..shown));
            }

            // Spaces at the start of a line stay, because they may be a program's...
            start = if end < self.len() { self.skip_lines(end) } else { end };
        }

        pieces
    }

    fn cut(&self, start: usize, units: usize) -> usize {
        let most = start + units;

        if most >= self.len() {
            return self.len();
        }

        let window = &self.units[start..most];
        let least = units / 2;
        let (line, space) = (u16::from(b'\n'), u16::from(b' '));
        let paragraph = window.windows(2).rposition(|pair| pair == [line, line]);
        let place = paragraph
            .filter(|at| *at >= least)
            .or_else(|| window.iter().rposition(|unit| *unit == line).filter(|at| *at >= least))
            .or_else(|| window.iter().rposition(|unit| *unit == space).filter(|at| *at >= least));

        match place {
            Some(at) => start + at + 1,
            // Not in the middle of a character that takes two units...
            None if (0xD800..0xDC00).contains(&self.units[most - 1]) => most - 1,
            None => most,
        }
    }

    fn skip_blank(&self, from: usize) -> usize {
        let blank = self.units[from..].iter().take_while(|unit| is_blank(**unit));

        from + blank.count()
    }

    fn skip_lines(&self, from: usize) -> usize {
        let lines = self.units[from..].iter().take_while(|unit| **unit == u16::from(b'\n'));

        from + lines.count()
    }

    fn part(&self, range: Range<usize>) -> Self {
        let entities = self.entities.iter().filter_map(|entity| {
            let start = entity.offset.max(range.start);
            let end = (entity.offset + entity.length).min(range.end);

            (start < end).then(|| Entity {
                offset: start - range.start,
                length: end - start,
                ..entity.clone()
            })
        });

        Self {
            entities: entities.collect(),
            units: self.units[range.clone()].to_vec(),
        }
    }
}

fn is_blank(unit: u16) -> bool {
    b" \n\t\r".iter().any(|blank| unit == u16::from(*blank))
}

/// Turns Markdown into text and formatting as it's read.
#[derive(Default)]
struct Writer {
    rich: Rich,
    /// Where each part that's still open started.
    open: Vec<usize>,
    /// The next number of each list that's open, or nothing for one with bullets.
    lists: Vec<Option<u64>>,
    /// Addresses of the links that are open.
    links: Vec<Option<String>>,
    language: Option<String>,
    /// An item was just started, so what comes next goes on its line.
    in_item: bool,
}

impl Writer {
    fn write(&mut self, event: Event<'_>) {
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::Text(text) | Event::Html(text) | Event::InlineHtml(text) => {
                self.in_item = false;
                self.rich.push(&text);
            }
            Event::Code(text) => {
                self.in_item = false;
                let start = self.rich.len();
                self.rich.push(&text);
                self.rich.mark("code", start);
            }
            Event::SoftBreak | Event::HardBreak => self.rich.push("\n"),
            Event::Rule => {
                self.separate();
                self.rich.push("———");
            }
            Event::TaskListMarker(done) => self.rich.push(if done { "☑ " } else { "☐ " }),
            // These are only read when they're turned on...
            Event::FootnoteReference(text) | Event::InlineMath(text) | Event::DisplayMath(text) => {
                self.rich.push(&text);
            }
        }
    }

    fn start(&mut self, tag: Tag<'_>) {
        match tag {
            Tag::Paragraph | Tag::HtmlBlock => return self.separate(),
            Tag::Heading { .. } | Tag::BlockQuote(_) | Tag::Table(_) => {
                self.separate();
                // Whatever is in it starts here, and not after another blank line...
                self.in_item = true;
            }
            Tag::CodeBlock(kind) => {
                self.separate();
                self.language = match kind {
                    CodeBlockKind::Fenced(language) => language
                        .split_whitespace()
                        .next()
                        .map(|language| language.chars().take(30).collect()),
                    CodeBlockKind::Indented => None,
                };
            }
            Tag::List(first) => {
                if self.lists.is_empty() {
                    self.separate();
                }

                return self.lists.push(first);
            }
            Tag::Item => {
                self.new_line();
                self.rich.push(&"  ".repeat(self.lists.len().saturating_sub(1)));

                match self.lists.last_mut() {
                    Some(Some(number)) => {
                        let mark = format!("{number}. ");
                        *number += 1;
                        self.rich.push(&mark);
                    }
                    _ => self.rich.push("• "),
                }

                self.in_item = true;
                return;
            }
            Tag::Link { dest_url, .. } | Tag::Image { dest_url, .. } => self.links.push(web_address(&dest_url)),
            Tag::Emphasis | Tag::Strong | Tag::Strikethrough => {}
            _ => return,
        }

        self.open.push(self.rich.len());
    }

    fn end(&mut self, tag: TagEnd) {
        let kind = match tag {
            TagEnd::Heading(_) | TagEnd::Strong => "bold",
            TagEnd::Emphasis => "italic",
            TagEnd::Strikethrough => "strikethrough",
            TagEnd::BlockQuote(_) => "blockquote",
            TagEnd::CodeBlock | TagEnd::Table => {
                while self.rich.units.last() == Some(&u16::from(b'\n')) {
                    self.rich.units.pop();
                }

                "pre"
            }
            TagEnd::Link | TagEnd::Image => {
                let (start, url) = (self.open.pop().unwrap_or_default(), self.links.pop().flatten());

                if url.is_some() {
                    self.rich.mark_with("text_link", start, url, None);
                }

                return;
            }
            TagEnd::List(_) => {
                self.lists.pop();
                return;
            }
            TagEnd::TableCell => return self.rich.push("  "),
            TagEnd::TableHead | TagEnd::TableRow => {
                while self.rich.units.last() == Some(&u16::from(b' ')) {
                    self.rich.units.pop();
                }

                return self.rich.push("\n");
            }
            _ => return,
        };
        let (start, language) = (self.open.pop().unwrap_or_default(), self.language.take());

        self.rich.mark_with(kind, start, None, language);
    }

    /// Leave a blank line before the next part, or go on after a bullet.
    fn separate(&mut self) {
        if std::mem::take(&mut self.in_item) || self.rich.is_empty() {
            return;
        }

        self.new_line();

        if self.lists.is_empty() {
            self.rich.push("\n");
        }
    }

    fn new_line(&mut self) {
        if !self.rich.is_empty() && self.rich.units.last() != Some(&u16::from(b'\n')) {
            self.rich.push("\n");
        }
    }
}

/// Only pages on the web can be linked to.
fn web_address(address: &str) -> Option<String> {
    let is_web = address.starts_with("https://") || address.starts_with("http://");

    (is_web && address.len() <= 2048).then(|| address.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The formatted parts, as `kind:text`.
    fn marked(rich: &Rich) -> Vec<String> {
        rich.entities
            .iter()
            .map(|entity| {
                let units = &rich.units[entity.offset..entity.offset + entity.length];

                format!("{}:{}", entity.kind, String::from_utf16_lossy(units))
            })
            .collect()
    }

    #[test]
    fn markdown_becomes_formatting() {
        let rich = Rich::markdown(
            "# Done 😀\n\nI **fixed** it in `a_b.rs`, _really_.\nSee [the docs](https://a.test/x).\n\n\
             - one\n- two\n  1. inner\n\n```sh\nls <b>\n```\n\n> quoted\n\nEnd",
        );

        assert_eq!(
            rich.text(),
            "Done 😀\n\nI fixed it in a_b.rs, really.\nSee the docs.\n\n• one\n• two\n  1. inner\n\nls <b>\n\n\
             quoted\n\nEnd"
        );
        assert_eq!(
            marked(&rich),
            [
                "bold:Done 😀",
                "bold:fixed",
                "code:a_b.rs",
                "italic:really",
                "text_link:the docs",
                "pre:ls <b>",
                "blockquote:quoted",
            ]
        );
        assert_eq!(rich.entities[5].language.as_deref(), Some("sh"));
    }

    #[test]
    fn html_and_odd_addresses_stay_text() {
        let rich = Rich::markdown("<b>hi</b> [run](javascript:alert) [file](/etc/passwd)");

        assert_eq!(rich.text(), "<b>hi</b> run file");
        assert_eq!(marked(&rich), [""; 0]);
    }

    #[test]
    fn a_table_keeps_its_rows() {
        let rich = Rich::markdown("| a | b |\n|---|---|\n| 1 | 2 |\n| 3 | 4 |");

        assert_eq!(rich.text(), "a  b\n1  2\n3  4");
        assert_eq!(marked(&rich), ["pre:a  b\n1  2\n3  4"]);
    }

    #[test]
    fn long_text_is_cut_between_paragraphs() {
        let text = format!("{}\n\n{}\n\n{}", "a".repeat(3000), "b".repeat(1000), "c".repeat(500));
        let pieces = Rich::plain(&text).split();

        assert_eq!(pieces.len(), 2);
        assert_eq!(
            pieces[0].text(),
            format!("{}\n\n{}", "a".repeat(3000), "b".repeat(1000))
        );
        assert_eq!(pieces[1].text(), "c".repeat(500));
    }

    #[test]
    fn no_character_is_cut_in_half_and_formatting_carries_on() {
        let mut rich = Rich::plain("x");
        rich.push_bold(&"😀".repeat(5000));
        let pieces = rich.split();

        assert_eq!(pieces.iter().map(Rich::text).collect::<String>(), rich.text());
        assert!(pieces.iter().all(|piece| piece.len() <= MOST_UNITS));
        assert!(pieces.iter().all(|piece| piece.entities.len() == 1));
        assert_eq!(pieces[1].entities[0].offset, 0);
    }

    #[test]
    fn blank_text_sends_nothing() {
        assert!(Rich::plain(" \n\n ").split().is_empty());
    }
}
