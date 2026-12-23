use rmcp::model::{CallToolResult, ContentBlock, ResourceContents};

use super::Returned;

/// About fifteen thousand tokens. More would crowd out the rest of the chat.
const MAX_RESULT_CHARS: usize = 60_000;

const UNSEEN: &str = "[It also sent a picture, sound or file, which you can't see.]";

pub struct Results;

impl Results {
    /// Turn a tool's answer into text, and cut it off where it gets too long.
    pub fn read(result: CallToolResult) -> Returned {
        let mut parts: Vec<String> = result.content.iter().map(read_block).collect();
        parts.dedup_by(|a, b| a == UNSEEN && b == UNSEEN);

        // The text is meant to say the same thing, so this is only for servers without any...
        if parts.iter().all(|part| part.trim().is_empty())
            && let Some(structured) = &result.structured_content
        {
            parts = vec![serde_json::to_string_pretty(structured).unwrap_or_default()];
        }

        Returned {
            text: cut(&parts.join("\n\n")),
            failed: result.is_error.unwrap_or_default(),
        }
    }
}

fn read_block(block: &ContentBlock) -> String {
    match block {
        ContentBlock::Text(text) => text.text.clone(),
        ContentBlock::Resource(resource) => match &resource.resource {
            ResourceContents::TextResourceContents { uri, text, .. } => format!("{uri}\n{text}"),
            _ => UNSEEN.to_owned(),
        },
        ContentBlock::ResourceLink(link) => format!("{}: {}", link.name, link.uri),
        _ => UNSEEN.to_owned(),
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
        Results::read(serde_json::from_value(result).expect("a result"))
    }

    #[test]
    fn text_is_kept_and_pictures_are_mentioned_once() {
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
        assert!(returned.failed);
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
