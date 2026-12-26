//! What Markdown shows on the page.

use std::collections::HashMap;

use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};

/// The text that Markdown shows, without what nobody can select there: addresses, the language of code, the
/// numbers of a list and of footnotes. HTML stays text. `lib/shown.ts` reads it alike.
pub fn text(markdown: &str) -> String {
    let options =
        Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_FOOTNOTES;
    let mut body = Words::default();
    // Those are at the end of the page, in the order the text first mentions them...
    let mut footnotes: HashMap<String, Words> = HashMap::new();
    let mut inside: Option<(String, Words)> = None;
    let mut hidden = 0_u32;

    for event in Parser::new_ext(markdown, options) {
        let words = inside.as_mut().map_or(&mut body, |(_, words)| words);

        match event {
            // Another site's image is a button until someone asks for it...
            Event::Start(Tag::Image { dest_url, .. }) if hidden > 0 || is_on_a_site(&dest_url) => hidden += 1,
            Event::End(TagEnd::Image) => hidden = hidden.saturating_sub(1),
            _ if hidden > 0 => {}
            Event::Start(Tag::FootnoteDefinition(name)) => inside = Some((name.to_string(), Words::default())),
            Event::End(TagEnd::FootnoteDefinition) => {
                if let Some((name, words)) = inside.take() {
                    footnotes.entry(name).or_insert(words);
                }
            }
            Event::FootnoteReference(name) => words.mentions.push(name.to_string()),
            Event::Text(text) | Event::Code(text) | Event::Html(text) | Event::InlineHtml(text) => {
                words.text.push_str(&text);
            }
            Event::SoftBreak | Event::HardBreak | Event::Rule => words.text.push('\n'),
            Event::Start(tag) if is_block(tag.to_end()) => words.text.push('\n'),
            Event::End(tag) if is_block(tag) => words.text.push('\n'),
            _ => {}
        }
    }

    let mut left = std::mem::take(&mut body.mentions);
    let mut next = 0;

    while let Some(name) = left.get(next) {
        if let Some(note) = footnotes.remove(name) {
            body.text.push('\n');
            body.text.push_str(&note.text);
            left.extend(note.mentions);
        }

        next += 1;
    }

    body.text
}

#[derive(Default)]
struct Words {
    text: String,
    /// The footnotes it mentions.
    mentions: Vec<String>,
}

fn is_on_a_site(address: &str) -> bool {
    let address = address.to_ascii_lowercase();

    address.starts_with("http:") || address.starts_with("https:")
}

const fn is_block(tag: TagEnd) -> bool {
    !matches!(
        tag,
        TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough | TagEnd::Link | TagEnd::Image
    )
}
