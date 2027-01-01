use laravel::http::client::reqwest::Url;
use laravel::time::Timestamp;
use serde_json::Value;

use super::{is_id, is_theirs};
use crate::services::chat_apps::{Attached, Incoming};
use crate::services::chat_text::without_name;

/// Read a message that someone in this company wrote to the bot, alone or by naming it in a group or a channel.
/// Everything else Teams tells a bot is nothing: that someone added it, reacted or changed a message.
pub fn read(call: &Value, tenant: &str) -> Option<Incoming> {
    let text = |value: &Value| value.as_str().filter(|text| !text.is_empty()).map(ToOwned::to_owned);

    let is_ours = call["type"] == "message"
        && call["channelId"] == "msteams"
        && call["channelData"]["tenant"]["id"]
            .as_str()
            .is_some_and(|from| from.eq_ignore_ascii_case(tenant));

    if !is_ours {
        return None;
    }

    let name = match call["conversation"]["conversationType"].as_str()? {
        "personal" => None,
        "groupChat" | "channel" => Some(name_in(call)?),
        _ => return None,
    };

    // The other id is only for this bot, and this one stays the same...
    let sender = text(&call["from"]["aadObjectId"]).filter(|id| is_id(id))?;
    let sent: Timestamp = call["timestamp"].as_str()?.parse().ok()?;
    let files = call["attachments"].as_array().map(Vec::as_slice).unwrap_or_default();

    Some(Incoming {
        sender: sender.to_lowercase(),
        chat: conversation(call["serviceUrl"].as_str()?, call["conversation"]["id"].as_str()?)?,
        message: text(&call["id"])?,
        words: match name {
            Some(name) => without_name(call["text"].as_str().unwrap_or_default(), name),
            None => text(&call["text"]).unwrap_or_default(),
        },
        // An answer to someone in a group can come with their words in the text...
        forwarded: files
            .iter()
            .any(|file| is_forwarded(file) || name.is_some() && is_reply(file)),
        files: files.iter().filter_map(file).collect(),
        moment: sent.as_second().to_string(),
        name: text(&call["from"]["name"]),
        among_others: name.is_some(),
        pressed: None,
    })
}

/// How a message names the bot, exactly as it's in the text, if it does.
fn name_in(call: &Value) -> Option<&str> {
    let bot = call["recipient"]["id"].as_str().filter(|id| !id.is_empty())?;

    call["entities"]
        .as_array()?
        .iter()
        .find(|entity| entity["type"] == "mention" && entity["mentioned"]["id"] == bot)?["text"]
        .as_str()
}

/// Where to write to a conversation.
fn conversation(service: &str, id: &str) -> Option<String> {
    let mut address = Url::parse(service).ok().filter(|_| is_theirs(service))?;
    address.set_query(None);
    address.set_fragment(None);
    address
        .path_segments_mut()
        .ok()?
        .pop_if_empty()
        .extend(["v3", "conversations", id]);

    // A path can't hold these two, and a parser takes them for the folder itself or the one above...
    (!id.is_empty() && !matches!(id, "." | "..")).then(|| address.into())
}

/// A message comes a second time as HTML, and only that says what's from someone else.
fn is_forwarded(attached: &Value) -> bool {
    let kind = attached["contentType"].as_str().unwrap_or_default();

    kind.contains("forwarded")
        || attached["content"]
            .as_str()
            .is_some_and(|html| html.contains("schema.skype.com/Forward"))
}

fn is_reply(attached: &Value) -> bool {
    attached["content"]
        .as_str()
        .is_some_and(|html| html.contains("schema.skype.com/Reply"))
}

/// Pictures in a message can be read. Teams keeps other files elsewhere, where the bot has no way in.
fn file(attached: &Value) -> Option<Attached> {
    let kind = attached["contentType"].as_str().unwrap_or_default();

    // The second is what it answers...
    if matches!(kind, "text/html" | "messageReference") || kind.contains("forwarded") {
        return None;
    }

    let is_picture = kind.starts_with("image/");
    let ending = match kind {
        "image/jpeg" => "jpg",
        "image/gif" => "gif",
        "image/webp" => "webp",
        _ => "png",
    };

    Some(Attached {
        name: format!("picture.{ending}"),
        address: attached["contentUrl"]
            .as_str()
            .filter(|address| is_picture && is_theirs(address))
            .map(ToOwned::to_owned),
        size: None,
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const TENANT: &str = "72f988bf-86f1-41af-91ab-2d7cd011db47";

    fn call() -> Value {
        json!({
            "type": "message", "id": "1485983408511", "timestamp": "2017-02-01T21:10:07.437Z",
            "serviceUrl": "https://smba.trafficmanager.net/amer/", "channelId": "msteams",
            "from": { "id": "29:1XJKJ", "name": "Ada L", "aadObjectId": "7FAF8AB2-3d56-4244-b585-20c8a42ed2b8" },
            "conversation": { "conversationType": "personal", "id": "a:17I0/k?l" },
            "textFormat": "plain", "text": "Hello",
            "attachments": [{ "contentType": "text/html", "content": "<div>Hello</div>" }],
            "channelData": { "tenant": { "id": TENANT } }
        })
    }

    #[test]
    fn a_message_is_read() {
        let message = read(&call(), TENANT).expect("a message");

        assert_eq!(message.sender, "7faf8ab2-3d56-4244-b585-20c8a42ed2b8");
        assert_eq!(
            message.chat,
            "https://smba.trafficmanager.net/amer/v3/conversations/a:17I0%2Fk%3Fl"
        );
        assert_eq!((&*message.words, &*message.moment), ("Hello", "1485983407"));
        assert!(message.files.is_empty() && !message.forwarded);
    }

    #[test]
    fn nobody_else_gets_in() {
        for (path, value) in [
            ("/type", json!("messageUpdate")),
            ("/channelId", json!("webchat")),
            ("/conversation/conversationType", json!("groupChat")),
            ("/conversation/id", json!("..")),
            ("/channelData/tenant/id", json!("00000000-0000-0000-0000-000000000000")),
            ("/serviceUrl", json!("https://evil.test/")),
            ("/from/aadObjectId", Value::Null),
        ] {
            let mut call = call();
            *call.pointer_mut(path).expect("a field") = value;
            assert_eq!(read(&call, TENANT), None, "{path}");
        }
    }

    #[test]
    fn a_group_only_gets_in_by_naming_the_bot() {
        let mut call = call();
        call["recipient"] = json!({ "id": "28:bot", "name": "Nanocrew" });
        call["conversation"] = json!({ "conversationType": "channel", "id": "19:a@thread.tacv2;messageid=14" });
        call["text"] = json!("<at>Nanocrew</at> hello");
        assert_eq!(read(&call, TENANT), None);

        let naming = |id: &str| json!([{ "type": "mention", "mentioned": { "id": id }, "text": "<at>Nanocrew</at>" }]);
        call["entities"] = naming("29:someone");
        assert_eq!(read(&call, TENANT), None);

        call["entities"] = naming("28:bot");
        let message = read(&call, TENANT).expect("a message");
        assert_eq!((&*message.words, message.among_others), ("hello", true));
        assert!(
            message
                .chat
                .ends_with("/v3/conversations/19:a@thread.tacv2;messageid=14"),
            "{}",
            message.chat
        );
        assert!(!message.forwarded);

        call["attachments"][0]["content"] =
            json!("<blockquote itemtype=\"http://schema.skype.com/Reply\">x</blockquote>");
        assert!(read(&call, TENANT).expect("a message").forwarded);
    }

    #[test]
    fn pictures_come_along_and_forwards_are_marked() {
        let mut call = call();
        call["attachments"] = json!([
            { "contentType": "image/jpeg", "contentUrl": "https://smba.trafficmanager.net/amer/v3/attachments/1/views/original" },
            { "contentType": "application/vnd.microsoft.teams.file.download.info", "contentUrl": "https://a.sharepoint.com/x" },
            { "contentType": "text/html", "content": "<blockquote itemtype=\"http://schema.skype.com/Forward\">x</blockquote>" },
        ]);
        let message = read(&call, TENANT).expect("a message");

        assert!(message.forwarded);
        assert_eq!(message.files.len(), 2);
        assert!(message.files[0].address.is_some() && message.files[1].address.is_none());
    }
}
