use serde_json::Value;

use crate::services::chat_apps::{Attached, Incoming};
use crate::services::chat_text::without_name;

/// Read an event, if it's a message that someone in this company wrote to the bot, alone or by naming it in a group.
pub fn from_line(call: &Value, app: &str, bot: &str) -> Option<Incoming> {
    let (header, event) = (&call["header"], &call["event"]);
    let (sender, message) = (&event["sender"], &event["message"]);

    let is_ours = header["event_type"] == "im.message.receive_v1"
        && header["app_id"] == app
        && sender["sender_type"] == "user"
        // Companies can let their people write to each other's bots...
        && sender["tenant_key"].is_string()
        && sender["tenant_key"] == header["tenant_key"];

    if !is_ours {
        return None;
    }

    let name = match message["chat_type"].as_str()? {
        "p2p" => None,
        "group" | "topic_group" => {
            let mut named = message["mentions"].as_array()?.iter();

            Some(named.find(|person| !bot.is_empty() && person["id"]["open_id"] == bot)?["name"].as_str()?)
        }
        _ => return None,
    };
    let read = read(
        message,
        sender["sender_id"]["open_id"].as_str()?,
        message["message_type"].as_str()?,
        message["content"].as_str()?,
    )?;

    Some(match name {
        Some(name) => Incoming {
            words: without_name(&read.words, &format!("@{name}")),
            among_others: true,
            ..read
        },
        None => read,
    })
}

/// Read a message from the history of a chat, where it looks a bit different.
pub fn from_chat(message: &Value) -> Option<Incoming> {
    if message["sender"]["sender_type"] != "user" || message["deleted"] == true {
        return None;
    }

    read(
        message,
        message["sender"]["id"].as_str()?,
        message["msg_type"].as_str()?,
        message["body"]["content"].as_str()?,
    )
}

fn read(message: &Value, sender: &str, kind: &str, content: &str) -> Option<Incoming> {
    let id = message["message_id"].as_str().filter(|id| is_id(id))?;
    let sent: i64 = message["create_time"].as_str()?.parse().ok()?;
    let content: Value = serde_json::from_str(content).unwrap_or(Value::Null);
    let mut files = Vec::new();
    let mut words = match kind {
        "text" => content["text"].as_str().unwrap_or_default().to_owned(),
        "post" => post(&content, id, &mut files),
        _ => {
            files.extend(file(&content, kind, id));
            String::new()
        }
    };

    // People are numbered in the text, and named next to it. The highest first, or "@_user_1" would also be
    // the start of "@_user_10"...
    for person in message["mentions"].as_array().into_iter().flatten().rev() {
        if let (Some(key), Some(name)) = (person["key"].as_str(), person["name"].as_str())
            && !key.is_empty()
        {
            words = words.replace(key, &format!("@{name}"));
        }
    }

    Some(Incoming {
        sender: sender.to_owned(),
        chat: message["chat_id"].as_str().filter(|id| is_id(id))?.to_owned(),
        message: id.to_owned(),
        words,
        // Several at once say so. Lark doesn't tell a bot when a single one was...
        forwarded: kind == "merge_forward",
        files,
        moment: (sent / 1_000).to_string(),
        name: None,
        among_others: false,
        pressed: None,
    })
}

/// Text with formatting. It's a list of lines, and each is a list of parts.
fn post(content: &Value, message: &str, files: &mut Vec<Attached>) -> String {
    let title = content["title"].as_str().filter(|title| !title.is_empty());
    let mut lines: Vec<_> = title.map(ToOwned::to_owned).into_iter().collect();

    for line in content["content"].as_array().into_iter().flatten() {
        let mut words = String::new();

        for part in line.as_array().into_iter().flatten() {
            let text = |name: &str| part[name].as_str().unwrap_or_default();

            match text("tag") {
                "text" => words.push_str(text("text")),
                "a" if text("text") == text("href") => words.push_str(text("href")),
                "a" => words.push_str(&format!("{} ({})", text("text"), text("href"))),
                // The number stays if there's no name yet...
                "at" if text("user_name").is_empty() => words.push_str(text("user_id")),
                "at" => words.push_str(&format!("@{}", text("user_name"))),
                "code_block" => words.push_str(&format!("```\n{}\n```", text("text"))),
                "img" => files.extend(file(part, "image", message)),
                "media" => files.extend(file(part, "media", message)),
                _ => {}
            }
        }

        lines.push(words);
    }

    lines.join("\n").trim().to_owned()
}

/// A file in a message, and where to read it from.
fn file(content: &Value, kind: &str, message: &str) -> Option<Attached> {
    let (key, group, usual) = match kind {
        "image" => ("image_key", "image", "picture.png"),
        "file" => ("file_key", "file", "file"),
        "audio" => ("file_key", "file", "audio.ogg"),
        "media" => ("file_key", "file", "video.mp4"),
        _ => return None,
    };
    let key = content[key].as_str()?;

    Some(Attached {
        name: content["file_name"].as_str().unwrap_or(usual).to_owned(),
        address: is_id(key).then(|| format!("{message}/resources/{key}?type={group}")),
        size: None,
    })
}

/// Whether it's a file's address as written here, so nothing else is ever asked for.
pub fn is_file(address: &str) -> bool {
    address
        .split_once("/resources/")
        .and_then(|(message, rest)| Some((message, rest.split_once("?type=")?)))
        .is_some_and(|(message, (key, group))| is_id(message) && is_id(key) && matches!(group, "image" | "file"))
}

/// Whether it's something Lark could call a message, a chat or a file. It goes into an address.
pub fn is_id(text: &str) -> bool {
    (1..=200).contains(&text.len())
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const APP: &str = "cli_9f5343c580712544";
    const BOT: &str = "ou_bot";

    fn call(kind: &str, content: &Value) -> Value {
        json!({
            "schema": "2.0",
            "header": { "event_id": "5e37", "event_type": "im.message.receive_v1", "app_id": APP,
                "tenant_key": "2ca1d211f64f6438" },
            "event": {
                "sender": { "sender_id": { "open_id": "ou_84aad35d" }, "sender_type": "user",
                    "tenant_key": "2ca1d211f64f6438" },
                "message": { "message_id": "om_5ce6d572", "create_time": "1609073151345", "chat_id": "oc_5ce6d572",
                    "chat_type": "p2p", "message_type": kind, "content": content.to_string(),
                    "mentions": [{ "key": "@_user_1", "name": "Tom" }, { "key": "@_user_10", "name": "Mia" }] }
            }
        })
    }

    fn read(kind: &str, content: &Value) -> Incoming {
        from_line(&call(kind, content), APP, BOT).expect("a message")
    }

    #[test]
    fn text_is_read_with_names() {
        let message = read("text", &json!({ "text": "Ask @_user_10, not @_user_1" }));

        assert_eq!(message.words, "Ask @Mia, not @Tom");
        assert_eq!((&*message.sender, &*message.chat), ("ou_84aad35d", "oc_5ce6d572"));
        assert_eq!(message.moment, "1609073151");
    }

    #[test]
    fn a_group_only_gets_in_by_naming_the_bot() {
        let mut call = call("text", &json!({ "text": "@_user_1 look at this with @_user_2" }));
        call["event"]["message"]["chat_type"] = json!("group");
        call["event"]["message"]["mentions"] = json!([
            { "key": "@_user_1", "name": "Crew bot", "id": { "open_id": BOT } },
            { "key": "@_user_2", "name": "Mia", "id": { "open_id": "ou_mia" } },
        ]);
        let message = from_line(&call, APP, BOT).expect("a message");
        assert_eq!(
            (&*message.words, message.among_others),
            ("look at this with @Mia", true)
        );

        assert_eq!(from_line(&call, APP, "ou_other"), None);
    }

    #[test]
    fn formatted_text_is_read_with_its_links_and_pictures() {
        let message = read(
            "post",
            &json!({ "title": "Plan", "content": [
                [{ "tag": "text", "text": "See " }, { "tag": "a", "text": "this", "href": "https://a.test/x" }],
                [{ "tag": "img", "image_key": "img_1" }],
                [{ "tag": "code_block", "text": "ls" }, { "tag": "at", "user_id": "@_user_1", "user_name": "" }],
            ] }),
        );

        assert_eq!(message.words, "Plan\nSee this (https://a.test/x)\n\n```\nls\n```@Tom");
        assert_eq!(
            message.files[0].address.as_deref(),
            Some("om_5ce6d572/resources/img_1?type=image")
        );
    }

    #[test]
    fn files_are_read_from_their_message() {
        let file = read("file", &json!({ "file_key": "f-1", "file_name": "a.pdf" }))
            .files
            .remove(0);
        assert_eq!(file.name, "a.pdf");
        assert!(file.address.is_some_and(|address| is_file(&address)));

        let odd = read("file", &json!({ "file_key": "../../x", "file_name": "a.pdf" }))
            .files
            .remove(0);
        assert_eq!(odd.address, None);

        for address in [
            "",
            "om_1/resources/../x?type=image",
            "om_1/resources/a?type=image&x=1",
            "/resources/?type=file",
        ] {
            assert!(!is_file(address), "{address}");
        }

        let sticker = read("sticker", &json!({ "file_key": "f-1" }));
        assert!(sticker.files.is_empty() && sticker.words.is_empty());
    }

    #[test]
    fn nobody_else_gets_in() {
        for (path, value) in [
            ("/header/event_type", json!("im.message.message_read_v1")),
            ("/header/app_id", json!("cli_other")),
            ("/event/sender/tenant_key", json!("736588c9260f175e")),
            ("/event/sender/tenant_key", Value::Null),
            ("/event/sender/sender_type", json!("app")),
            ("/event/message/chat_type", json!("group")),
            ("/event/message/chat_id", json!("oc_1&x")),
        ] {
            let mut call = call("text", &json!({ "text": "Hi" }));
            *call.pointer_mut(path).expect("a field") = value;
            assert_eq!(from_line(&call, APP, BOT), None, "{path}");
        }
    }
}
