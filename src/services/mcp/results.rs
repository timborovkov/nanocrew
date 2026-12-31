use rmcp::model::{CallToolResult, ContentBlock, ResourceContents};

use super::Returned;
use super::sent_files::SentFile;

/// About fifteen thousand tokens. More would crowd out the rest of the chat.
const MAX_RESULT_CHARS: usize = 60_000;

/// More than a nano would look at.
const MAX_FILES: usize = 10;

const UNSEEN: &str = "[It also sent a picture, sound or file, which you can't see.]";
const LEFT_OUT: &str = "[It sent more files than you can get at once. The rest were left out.]";

pub struct Results;

enum Part {
    Text(String),
    File(Option<SentFile>),
}

impl Results {
    /// Turn a tool's answer into text and files, and cut the text off where it gets too long.
    ///
    /// `is_download` says that it's Google Drive's, which sends a whole file as text.
    pub fn read(result: CallToolResult, is_download: bool) -> Returned {
        let failed = result.is_error.unwrap_or_default();
        let mut parts: Vec<String> = Vec::new();
        let mut files = Vec::new();

        for block in &result.content {
            let text = match read_block(block) {
                Part::Text(text) => text,
                // One that says why it failed has nothing to work with...
                Part::File(Some(_)) if failed => UNSEEN.to_owned(),
                Part::File(Some(_)) if files.len() == MAX_FILES => LEFT_OUT.to_owned(),
                Part::File(Some(file)) => {
                    files.push(file);
                    continue;
                }
                Part::File(None) => UNSEEN.to_owned(),
            };

            // Once is enough for a note...
            if ![UNSEEN, LEFT_OUT].contains(&text.as_str()) || !parts.contains(&text) {
                parts.push(text);
            }
        }

        // The text is meant to say the same thing, so this is only for servers without any. Next to a file, it may be
        // the same file again...
        if files.is_empty()
            && parts.iter().all(|part| part.trim().is_empty())
            && let Some(structured) = &result.structured_content
        {
            parts = vec![serde_json::to_string_pretty(structured).unwrap_or_default()];
        }

        if is_download
            && let ([answer], [], false) = (&parts[..], &files[..], failed)
            && let Some(file) = SentFile::downloaded(answer)
        {
            parts.clear();
            files.push(file);
        }

        Returned {
            text: cut(&parts.join("\n\n")),
            files,
            failed,
        }
    }
}

fn read_block(block: &ContentBlock) -> Part {
    match block {
        ContentBlock::Text(text) => Part::Text(text.text.clone()),
        ContentBlock::Image(image) => Part::File(SentFile::read("picture", &image.mime_type, &image.data)),
        ContentBlock::Audio(sound) => Part::File(SentFile::read("sound", &sound.mime_type, &sound.data)),
        ContentBlock::Resource(resource) => match &resource.resource {
            ResourceContents::TextResourceContents { uri, text, .. } => Part::Text(format!("{uri}\n{text}")),
            ResourceContents::BlobResourceContents {
                uri, mime_type, blob, ..
            } => Part::File(SentFile::embedded(uri, mime_type.as_deref().unwrap_or_default(), blob)),
            _ => Part::File(None),
        },
        ContentBlock::ResourceLink(link) => Part::Text(format!("{}: {}", link.name, link.uri)),
        _ => Part::File(None),
    }
}

pub fn cut(text: &str) -> String {
    let Some((end, _)) = text.char_indices().nth(MAX_RESULT_CHARS) else {
        return text.to_owned();
    };
    let left_out = text[end..].chars().count();

    format!(
        "{}\n\n[Cut off here. {left_out} more characters were left out.]",
        &text[..end]
    )
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn read(result: serde_json::Value) -> Returned {
        Results::read(serde_json::from_value(result).expect("a result"), false)
    }

    #[test]
    fn what_comes_with_an_error_is_mentioned_once() {
        let returned = read(json!({
            "isError": true,
            "content": [
                { "type": "text", "text": "Hello" },
                { "type": "image", "data": "AAAA", "mimeType": "image/png" },
                { "type": "image", "data": "AAAA", "mimeType": "image/png" },
                { "type": "resource", "resource": { "uri": "note://1", "text": "Buy milk" } },
            ],
        }));

        assert_eq!(returned.text, format!("Hello\n\n{UNSEEN}\n\nnote://1\nBuy milk"));
        assert!(returned.failed && returned.files.is_empty());
    }

    #[test]
    fn files_come_out_of_the_text() {
        let returned = read(json!({
            "content": [
                { "type": "text", "text": "Here." },
                { "type": "image", "data": "iVBORw0KGgo=", "mimeType": "image/png" },
                { "type": "audio", "data": "not base64!", "mimeType": "audio/wav" },
                { "type": "resource", "resource": { "uri": "file:///../an%20invoice.pdf", "blob": "JVBERi0xLjc=" } },
            ],
        }));
        let names: Vec<_> = returned.files.iter().map(|file| file.name.as_str()).collect();

        assert_eq!(returned.text, format!("Here.\n\n{UNSEEN}"));
        assert_eq!(names, ["picture.png", "an invoice.pdf"]);
        assert_eq!(returned.files[1].bytes.as_deref(), Some(&b"%PDF-1.7"[..]));
    }

    #[test]
    fn a_file_is_not_repeated_in_the_text() {
        let returned = read(json!({
            "content": [{ "type": "image", "data": "iVBORw0KGgo=", "mimeType": "image/png" }],
            "structuredContent": { "data": "iVBORw0KGgo=" },
        }));

        assert_eq!((returned.text.as_str(), returned.files.len()), ("", 1));
    }

    #[test]
    fn only_so_many_files_are_taken() {
        let picture = json!({ "type": "image", "data": "iVBORw0KGgo=", "mimeType": "image/png" });
        let returned = read(json!({ "content": vec![picture; MAX_FILES + 3] }));

        assert_eq!(returned.files.len(), MAX_FILES);
        assert_eq!(returned.text, LEFT_OUT);
    }

    #[test]
    fn a_download_from_google_drive_is_a_file() {
        let file = json!({ "id": "1", "title": "Invoice", "mimeType": "application/pdf", "content": "JVBERi0xLjc=" });
        let text = json!({ "content": [{ "type": "text", "text": file.to_string() }], "structuredContent": file });

        for answer in [text, json!({ "content": [], "structuredContent": file })] {
            let returned = Results::read(serde_json::from_value(answer).expect("a result"), true);

            assert_eq!(returned.text, "");
            assert_eq!(returned.files[0].name, "Invoice.pdf");
        }

        // Another server's text stays as it is, also when it looks the same...
        let note = json!({ "id": "1", "title": "List", "mimeType": "text/plain", "content": "milk" }).to_string();
        let returned = read(json!({ "content": [{ "type": "text", "text": note }] }));
        assert_eq!((returned.text, returned.files.len()), (note, 0));
    }

    #[test]
    fn data_is_used_when_there_is_no_text() {
        let returned = read(json!({ "content": [], "structuredContent": { "total": 3 } }));

        assert_eq!(returned.text, "{\n  \"total\": 3\n}");
    }

    #[test]
    fn a_long_result_is_cut_off() {
        let text = "é".repeat(MAX_RESULT_CHARS + 5);
        let returned = read(json!({ "content": [{ "type": "text", "text": text }] }));

        assert!(
            returned
                .text
                .ends_with("[Cut off here. 5 more characters were left out.]")
        );
        assert!(returned.text.chars().count() < MAX_RESULT_CHARS + 100);
    }
}
