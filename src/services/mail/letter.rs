//! Writes a mail: plain text, and the same as simple HTML.

use laravel::time::Timestamp;
use mail_builder::MessageBuilder;
use mail_builder::headers::address::Address;
use mail_builder::headers::message_id::MessageId;
use mail_builder::headers::raw::Raw;
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

use super::message::Thread;
use crate::services::hidden::reveal;

/// What to send.
pub struct Letter<'l> {
    /// Without angle brackets. Give it the same one if it's sent again.
    pub id: &'l str,
    /// Who it's from, by name.
    pub name: &'l str,
    pub from: &'l str,
    pub to: &'l [&'l str],
    pub cc: &'l [&'l str],
    /// Where an answer goes, if that's not where it's from.
    pub answer_to: Option<&'l str>,
    pub subject: &'l str,
    /// In Markdown, as nanos write it.
    pub text: &'l str,
    pub files: &'l [Attached],
    /// Whether nobody saw it first. Then it says it was sent by a program, so nothing that's polite answers it by
    /// itself.
    pub is_automatic: bool,
    /// The mail it answers.
    pub answers: Option<&'l Thread>,
    pub at: Timestamp,
}

pub struct Attached {
    pub name: String,
    pub bytes: Vec<u8>,
}

impl Letter<'_> {
    pub fn write(&self) -> laravel::Result<Vec<u8>> {
        let text = reveal(self.text);
        let name = in_one_line(self.name);
        let subject = in_one_line(self.subject);
        let mut mail = MessageBuilder::new()
            .message_id(self.id)
            .date(self.at.as_second())
            .from(Address::new_address(Some(name.as_str()), self.from))
            .to(self.to.to_vec())
            .subject(subject.as_str())
            .text_body(text.as_str())
            .html_body(html(&text));

        if self.is_automatic {
            mail = mail
                .header("Auto-Submitted", Raw::new("auto-replied"))
                // The same for some servers that go by nothing else...
                .header("X-Auto-Response-Suppress", Raw::new("All"));
        }

        if !self.cc.is_empty() {
            mail = mail.cc(self.cc.to_vec());
        }

        for file in self.files {
            mail = mail.attachment(kind_of(&file.name), file.name.as_str(), file.bytes.as_slice());
        }

        if let Some(address) = self.answer_to {
            mail = mail.reply_to(address);
        }

        if let Some(thread) = self.answers
            && let Some(id) = &thread.message_id
        {
            let bare = |id: &str| id.trim_matches(['<', '>']).to_owned();
            let before = thread.references.iter().chain(&thread.in_reply_to);
            let mut before: Vec<_> = before.filter(|other| *other != id).map(|id| bare(id)).collect();
            before.dedup();
            before.push(bare(id));
            mail = mail.in_reply_to(bare(id)).references(MessageId::from(before));
        }

        Ok(mail.write_to_vec()?)
    }
}

/// The subject of an answer. Mail programs go by it too.
pub fn answer_to(subject: &str) -> String {
    let is_answer = subject.get(..3).is_some_and(|start| start.eq_ignore_ascii_case("re:"));

    if is_answer {
        subject.to_owned()
    } else {
        format!("Re: {subject}").trim_end().to_owned()
    }
}

/// What a subject or a name reads as, on one line and with nothing hidden in it.
pub fn in_one_line(text: &str) -> String {
    let words: Vec<_> = text.split_whitespace().collect();

    reveal(&words.join(" "))
}

/// What a mail program should open a file with, by the end of its name.
fn kind_of(name: &str) -> &'static str {
    let end = name.rsplit_once('.').map_or("", |(_, end)| end).to_ascii_lowercase();

    match end.as_str() {
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "csv" => "text/csv",
        "ics" => "text/calendar",
        "zip" => "application/zip",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        // Never as text that a program shows by itself, because a page could be in it...
        _ => "application/octet-stream",
    }
}

/// Markdown as HTML that any mail program shows, and that loads nothing. Whatever HTML is in it stays text,
/// and a picture is only its description, because loading one could tell someone what a nano has read.
fn html(markdown: &str) -> String {
    let options = Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS;
    let mut writer = Writer {
        html: String::from("<!doctype html><html><body>"),
        in_head: false,
        links: Vec::new(),
    };

    for event in Parser::new_ext(markdown, options) {
        writer.write(event);
    }

    writer.html + "</body></html>"
}

struct Writer {
    html: String,
    /// In the first row of a table.
    in_head: bool,
    /// Whether each link we're in became one.
    links: Vec<bool>,
}

impl Writer {
    fn write(&mut self, event: Event<'_>) {
        match event {
            Event::Start(tag) => self.start(&tag),
            Event::End(tag) => self.end(tag),
            Event::Text(text) | Event::Html(text) | Event::InlineHtml(text) => self.text(&text),
            Event::Code(code) => {
                self.html.push_str("<code>");
                self.text(&code);
                self.html.push_str("</code>");
            }
            Event::SoftBreak | Event::HardBreak => self.html.push_str("<br>\n"),
            Event::Rule => self.html.push_str("<hr>\n"),
            Event::TaskListMarker(is_done) => self.html.push_str(if is_done { "☑ " } else { "☐ " }),
            // Only with options that aren't on...
            Event::FootnoteReference(text) | Event::InlineMath(text) | Event::DisplayMath(text) => self.text(&text),
        }
    }

    fn start(&mut self, tag: &Tag<'_>) {
        match tag {
            Tag::Paragraph => self.html.push_str("<p>"),
            Tag::Heading { .. } => self.html.push_str("<h3>"),
            Tag::BlockQuote(_) => self.html.push_str("<blockquote>"),
            Tag::CodeBlock(CodeBlockKind::Fenced(_) | CodeBlockKind::Indented) => self.html.push_str("<pre>"),
            Tag::List(None) => self.html.push_str("<ul>"),
            Tag::List(Some(first)) => self.html.push_str(&format!("<ol start=\"{first}\">")),
            Tag::Item => self.html.push_str("<li>"),
            Tag::Table(_) => self
                .html
                .push_str("<table border=\"1\" cellpadding=\"4\" cellspacing=\"0\">"),
            Tag::TableHead => {
                self.in_head = true;
                self.html.push_str("<tr>");
            }
            Tag::TableRow => self.html.push_str("<tr>"),
            Tag::TableCell => self
                .html
                .push_str(if self.in_head { "<th align=\"left\">" } else { "<td>" }),
            Tag::Emphasis => self.html.push_str("<em>"),
            Tag::Strong => self.html.push_str("<strong>"),
            Tag::Strikethrough => self.html.push_str("<s>"),
            Tag::Link { dest_url, .. } => {
                let is_fine = ["https://", "http://", "mailto:"]
                    .iter()
                    .any(|start| dest_url.to_ascii_lowercase().starts_with(start));
                self.links.push(is_fine);

                if is_fine {
                    self.html.push_str("<a href=\"");
                    self.text(dest_url);
                    self.html.push_str("\">");
                }
            }
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        self.html.push_str(match tag {
            TagEnd::Paragraph => "</p>\n",
            TagEnd::Heading(_) => "</h3>\n",
            TagEnd::BlockQuote(_) => "</blockquote>\n",
            TagEnd::CodeBlock => "</pre>\n",
            TagEnd::List(false) => "</ul>\n",
            TagEnd::List(true) => "</ol>\n",
            TagEnd::Item => "</li>\n",
            TagEnd::Table => "</table>\n",
            TagEnd::TableHead => {
                self.in_head = false;
                "</tr>\n"
            }
            TagEnd::TableRow => "</tr>\n",
            TagEnd::TableCell if self.in_head => "</th>",
            TagEnd::TableCell => "</td>",
            TagEnd::Emphasis => "</em>",
            TagEnd::Strong => "</strong>",
            TagEnd::Strikethrough => "</s>",
            TagEnd::Link if self.links.pop() == Some(true) => "</a>",
            _ => "",
        });
    }

    fn text(&mut self, text: &str) {
        for char in text.chars() {
            match char {
                '&' => self.html.push_str("&amp;"),
                '<' => self.html.push_str("&lt;"),
                '>' => self.html.push_str("&gt;"),
                '"' => self.html.push_str("&quot;"),
                other => self.html.push(other),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::mail::message::{Kind, Mail};

    fn body(markdown: &str) -> String {
        let html = html(markdown);
        let inner = html
            .strip_prefix("<!doctype html><html><body>")
            .and_then(|html| html.strip_suffix("</body></html>"));

        inner.expect("a page").replace('\n', "")
    }

    #[test]
    fn markdown_becomes_simple_html() {
        assert_eq!(
            body("# Hi\n\n**a** *b* `c<d`\n\n1. x\n2. y"),
            "<h3>Hi</h3><p><strong>a</strong> <em>b</em> <code>c&lt;d</code></p>\
             <ol start=\"1\"><li>x</li><li>y</li></ol>"
        );
        assert_eq!(
            body("|a|\n|-|\n|b|"),
            "<table border=\"1\" cellpadding=\"4\" cellspacing=\"0\"><tr><th align=\"left\">a</th></tr>\
             <tr><td>b</td></tr></table>"
        );
        assert_eq!(
            body("[a](https://example.com/?a=1&b=\"2)"),
            "<p><a href=\"https://example.com/?a=1&amp;b=&quot;2\">a</a></p>"
        );
    }

    #[test]
    fn nothing_in_it_loads_or_runs() {
        for markdown in [
            "![what](https://example.com/a.png)",
            "<img src=https://example.com/a.png onerror=alert(1)>",
            "<script>alert(1)</script>",
            "[a](javascript:alert(1))",
            "[a](data:text/html,b)",
            "[a](https://example.com/\"onmouseover=\"alert)",
        ] {
            let html = body(markdown);

            for never in ["<img", "<script", "\"javascript", "\"data", "\"onmouse", " onmouse"] {
                assert!(!html.contains(never), "{html}");
            }
        }
    }

    #[test]
    fn a_letter_reads_as_it_was_written() -> laravel::Result<()> {
        let thread = Thread {
            message_id: Some("<3@example.com>".to_owned()),
            in_reply_to: Some("<2@example.com>".to_owned()),
            references: vec!["<1@example.com>".to_owned(), "<2@example.com>".to_owned()],
        };
        let raw = Letter {
            id: "4@example.net",
            name: "Ädä\r\nBcc: eve@example.com",
            from: "box@example.net",
            to: &["ada@example.com"],
            cc: &[],
            answer_to: Some("box+ada-1@example.net"),
            subject: "Re: Grüße\r\nBcc: eve@example.com",
            text: "Hallo Ada,\n\n.\n\nfrom **me**\u{200b}",
            files: &[],
            is_automatic: true,
            answers: Some(&thread),
            at: "2026-12-24T10:00:00Z".parse().expect("a time"),
        }
        .write()?;
        let text = String::from_utf8_lossy(&raw).into_owned();
        let mail = Mail::read(raw).expect("a mail");
        let from = mail.from.as_ref().expect("a sender");

        assert_eq!(from.address, "box@example.net");
        assert_eq!(mail.to[0].address, "ada@example.com");
        assert_eq!(mail.subject, "Re: Grüße Bcc: eve@example.com");
        assert!(!text.contains("\nBcc"), "{text}");
        assert!(text.contains("Reply-To: <box+ada-1@example.net>"), "{text}");
        assert!(mail.text.starts_with("Hallo Ada,"), "{}", mail.text);
        assert!(mail.text.contains("⟨U+200B⟩"), "{}", mail.text);
        assert_eq!(mail.unproven.thread.message_id.as_deref(), Some("<4@example.net>"));
        assert_eq!(mail.unproven.thread.in_reply_to.as_deref(), Some("<3@example.com>"));
        assert_eq!(
            mail.unproven.thread.references,
            ["<1@example.com>", "<2@example.com>", "<3@example.com>"]
        );
        // Another install, or this one, never answers it...
        assert_ne!(mail.unproven.kind, Kind::Personal);
        assert!(!mail.unproven.kind.may_be_answered());

        Ok(())
    }

    #[test]
    fn a_letter_takes_files_and_copies() -> laravel::Result<()> {
        let bytes = b"%PDF\r\n.\r\n\0\xff".to_vec();
        let raw = Letter {
            id: "4@example.net",
            name: "Ada",
            from: "box@example.net",
            to: &["bo@example.com", "cy@example.com"],
            cc: &["di@example.com"],
            answer_to: None,
            subject: "The offer",
            text: "Here it is.",
            files: &[Attached {
                name: "Angebot für\"Bo\".pdf".to_owned(),
                bytes: bytes.clone(),
            }],
            is_automatic: false,
            answers: None,
            at: "2026-12-24T10:00:00Z".parse().expect("a time"),
        }
        .write()?;
        assert!(raw.is_ascii());
        let mail = Mail::read(raw).expect("a mail");
        let addresses = |people: &[crate::services::mail::message::Mailbox]| -> Vec<String> {
            people.iter().map(|person| person.address.clone()).collect()
        };

        assert_eq!(addresses(&mail.to), ["bo@example.com", "cy@example.com"]);
        assert_eq!(addresses(&mail.cc), ["di@example.com"]);
        assert_eq!(mail.attachments.len(), 1);
        assert!(
            mail.attachments[0].name.ends_with(".pdf"),
            "{}",
            mail.attachments[0].name
        );
        assert_eq!(mail.bytes_of(&mail.attachments[0]), bytes);
        // A person said yes to it, so a shop's help desk shouldn't drop it...
        assert!(mail.unproven.kind.may_be_answered());

        Ok(())
    }

    #[test]
    fn an_answer_keeps_its_subject() {
        assert_eq!(answer_to("Hi"), "Re: Hi");
        assert_eq!(answer_to("RE: Hi"), "RE: Hi");
        assert_eq!(answer_to(""), "Re:");
        assert_eq!(answer_to("é"), "Re: é");
    }
}
