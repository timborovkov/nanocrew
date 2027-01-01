use serde_json::Value;

use crate::services::chat_apps::{Attached, Incoming};

/// Something Meta sent about a number.
#[derive(Debug, PartialEq, Eq)]
pub enum News {
    Message(Incoming),
    /// Something we sent won't arrive, and what Meta says about that.
    Failed {
        /// The id it got when we sent it.
        id: String,
        code: i64,
        reason: String,
    },
}

/// Read what's new for one number.
pub fn read(body: &Value, phone: &str) -> Vec<News> {
    let list = |from: &Value| from.as_array().cloned().unwrap_or_default();
    let mut news = Vec::new();

    if body["object"] != "whatsapp_business_account" {
        return news;
    }

    for change in list(&body["entry"]).iter().flat_map(|entry| list(&entry["changes"])) {
        let value = &change["value"];

        if change["field"] != "messages" || value["metadata"]["phone_number_id"] != phone {
            continue;
        }

        let people = list(&value["contacts"]);
        news.extend(
            list(&value["messages"])
                .iter()
                .filter_map(|message| self::message(message, &people))
                .map(News::Message),
        );
        news.extend(list(&value["statuses"]).iter().filter_map(status));
    }

    news
}

fn status(status: &Value) -> Option<News> {
    match status["status"].as_str()? {
        "failed" => {
            let error = &status["errors"][0];

            Some(News::Failed {
                id: status["id"].as_str().unwrap_or_default().to_owned(),
                code: error["code"].as_i64().unwrap_or_default(),
                reason: error["title"].as_str().unwrap_or_default().chars().take(150).collect(),
            })
        }
        _ => None,
    }
}

fn message(message: &Value, people: &[Value]) -> Option<Incoming> {
    let text = |value: &Value| value.as_str().filter(|text| !text.is_empty()).map(ToOwned::to_owned);
    let kind = message["type"].as_str()?;

    // Nothing anyone wrote, or nothing for us alone. What Meta has no words for, it only names...
    let is_silent = |kind| {
        matches!(
            kind,
            "reaction" | "system" | "revoke" | "pin" | "keep_in_chat" | "poll_update"
        )
    };

    if is_silent(kind)
        || message["unsupported"]["type"].as_str().is_some_and(is_silent)
        || message["group_id"].is_string()
    {
        return None;
    }

    let phone = text(&message["from"]);
    // Someone's number can be hidden or change, but this stays...
    let sender = text(&message["from_user_id"]).or_else(|| phone.clone())?;
    let person = people.iter().find(|person| {
        person["user_id"] == sender.as_str() || phone.as_deref().is_some_and(|phone| person["wa_id"] == phone)
    });
    let about = &message[kind];
    let words = match kind {
        "text" => text(&about["body"]),
        "image" | "video" | "document" => text(&about["caption"]),
        "location" => Some(place(about)),
        _ => None,
    };
    let files = match kind {
        "image" | "video" | "document" | "audio" | "sticker" => vec![Attached {
            name: text(&about["filename"])
                .unwrap_or_else(|| name(kind, about["mime_type"].as_str().unwrap_or_default())),
            address: text(&about["id"]),
            size: None,
        }],
        _ => Vec::new(),
    };
    let context = &message["context"];

    Some(Incoming {
        chat: phone.unwrap_or_else(|| sender.clone()),
        sender,
        message: text(&message["id"])?,
        words: words.unwrap_or_default(),
        forwarded: context["forwarded"] == true || context["frequently_forwarded"] == true,
        files,
        moment: text(&message["timestamp"]).unwrap_or_default(),
        name: person.and_then(|person| text(&person["profile"]["name"])),
        among_others: false,
        pressed: None,
    })
}

fn place(about: &Value) -> String {
    let mut lines: Vec<_> = ["name", "address"]
        .into_iter()
        .filter_map(|part| about[part].as_str().map(ToOwned::to_owned))
        .collect();
    lines.push(format!("Location: {}, {}", about["latitude"], about["longitude"]));

    lines.join("\n")
}

fn name(kind: &str, media_type: &str) -> String {
    let kind = if kind == "audio" { "recording" } else { kind };
    let ending = match media_type.split(';').next().unwrap_or_default() {
        "image/jpeg" => "jpg",
        "image/png" => "png",
        "image/webp" => "webp",
        "video/mp4" => "mp4",
        "video/3gpp" => "3gp",
        "audio/ogg" => "ogg",
        "audio/mpeg" => "mp3",
        "audio/mp4" => "m4a",
        "audio/aac" => "aac",
        "audio/amr" => "amr",
        "application/pdf" => "pdf",
        _ => return kind.to_owned(),
    };

    format!("{kind}.{ending}")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn body(message: &Value) -> Value {
        json!({ "object": "whatsapp_business_account", "entry": [{ "id": "1", "changes": [{ "field": "messages", "value": {
            "metadata": { "phone_number_id": "99" },
            "contacts": [{ "profile": { "name": "Ada L" }, "wa_id": "16505551234", "user_id": "US.1" }],
            "messages": [message],
        } }] }] })
    }

    fn one(message: &Value) -> Option<Incoming> {
        match read(&body(message), "99").pop() {
            Some(News::Message(message)) => Some(message),
            _ => None,
        }
    }

    #[test]
    fn it_reads_who_wrote_what() {
        let sent = json!({ "from": "16505551234", "from_user_id": "US.1", "id": "wamid.1", "type": "text",
            "text": { "body": "Hi" } });
        let read = one(&sent).expect("a message");

        assert_eq!(
            (&*read.sender, &*read.chat, &*read.words),
            ("US.1", "16505551234", "Hi")
        );
        assert_eq!(read.name.as_deref(), Some("Ada L"));
        assert!(super::read(&body(&sent), "98").is_empty());

        // With a username, the number can be missing...
        let hidden = json!({ "from_user_id": "US.1", "id": "wamid.1", "type": "text", "text": { "body": "Hi" } });
        assert_eq!(one(&hidden).expect("a message").chat, "US.1");
    }

    #[test]
    fn it_reads_files_and_what_was_forwarded() {
        let read = one(
            &json!({ "from": "1", "id": "wamid.1", "type": "image", "context": { "forwarded": true },
            "image": { "id": "77", "caption": "Look", "mime_type": "image/jpeg" } }),
        )
        .expect("a message");
        assert_eq!(
            (&*read.words, &*read.files[0].name, read.forwarded),
            ("Look", "image.jpg", true)
        );
        assert_eq!(read.files[0].address.as_deref(), Some("77"));

        let voice = one(&json!({ "from": "1", "id": "wamid.1", "type": "audio",
            "audio": { "id": "77", "mime_type": "audio/ogg; codecs=opus", "voice": true } }))
        .expect("a message");
        assert_eq!(voice.files[0].name, "recording.ogg");
    }

    #[test]
    fn a_reaction_is_no_message() {
        assert!(
            one(&json!({ "from": "1", "id": "wamid.1", "type": "reaction", "reaction": { "emoji": "👍" } })).is_none()
        );
        assert!(
            one(&json!({ "from": "1", "id": "wamid.1", "type": "unsupported", "unsupported": { "type": "pin" } }))
                .is_none()
        );
        // This one gets an answer that it can't be read...
        assert_eq!(
            one(&json!({ "from": "1", "id": "wamid.1", "type": "unsupported" }))
                .expect("a message")
                .words,
            ""
        );
    }
}
