use serde_json::Value;

use super::{Api, PICK};
use crate::services::chat_apps::{Attached, Incoming};
use crate::services::chat_text::without_name;

/// Read a message from what came in on the line, if someone from this workspace wrote it to the bot, alone or by naming
/// it in a channel. Or the button they pressed in its own chat with them.
pub fn from_line(payload: &Value, workspace: &str, bot: &str) -> Option<Incoming> {
    if payload["type"] == "block_actions" {
        return from_press(payload, workspace);
    }

    let event = &payload["event"];
    let is_ours = payload["team_id"] == workspace && payload["is_ext_shared_channel"] != true;

    let channel = event["channel"].as_str()?;

    if !is_ours {
        return None;
    }

    // Someone can name it in its own chat too, but that comes as a message as well...
    if event["type"] == "app_mention" && !channel.starts_with('D') {
        return from_channel(event, channel, bot);
    }

    if event["type"] != "message" || event["channel_type"] != "im" {
        return None;
    }

    from_chat(event, channel)
}

/// Read a pressed option. Others could press in a channel, so nothing there counts.
fn from_press(payload: &Value, workspace: &str) -> Option<Incoming> {
    let user = &payload["user"];
    let chat = payload["channel"]["id"].as_str().filter(|id| id.starts_with('D'))?;
    let action = &payload["actions"][0];
    let is_ours = payload["team"]["id"] == workspace && (user["team_id"].is_null() || user["team_id"] == workspace);
    let is_pick = action["action_id"].as_str().is_some_and(|id| id.starts_with(PICK));

    if !is_ours || !is_pick {
        return None;
    }

    let moment = action["action_ts"].as_str().filter(|ts| is_number(ts))?;

    Some(Incoming {
        sender: user["id"].as_str()?.to_owned(),
        chat: chat.to_owned(),
        // It has no name of its own, and a message could be from the same moment...
        message: format!("{PICK}-{moment}"),
        words: String::new(),
        forwarded: false,
        files: Vec::new(),
        moment: moment.to_owned(),
        name: None,
        among_others: false,
        pressed: Some(action["value"].as_str()?.to_owned()),
    })
}

/// Read a message in a channel that names the bot. The answer goes in a thread under it, or in the one it's in.
fn from_channel(message: &Value, channel: &str, bot: &str) -> Option<Incoming> {
    let read = from_chat(message, channel)?;
    let thread = message["thread_ts"].as_str().filter(|ts| is_number(ts));

    Some(Incoming {
        chat: format!("{channel}/{}", thread.unwrap_or(&read.message)),
        words: without_name(&read.words, &format!("@{bot}")),
        among_others: true,
        ..read
    })
}

/// A channel and the message whose thread it's about, from how `from_channel` writes them.
pub fn place(chat: &str) -> (&str, Option<&str>) {
    chat.split_once('/')
        .map_or((chat, None), |(channel, thread)| (channel, Some(thread)))
}

/// Read a message in the private chat of someone and the bot.
pub fn from_chat(message: &Value, chat: &str) -> Option<Incoming> {
    let text = |value: &Value| value.as_str().map(plain).filter(|text| !text.trim().is_empty());
    // Changes, deletions and what other programs write have a subtype too...
    let is_written = matches!(
        message["subtype"].as_str(),
        None | Some("file_share" | "thread_broadcast")
    );

    if !is_written || !message["bot_id"].is_null() {
        return None;
    }

    // Slack calls a message by when it was sent...
    let moment = message["ts"].as_str().filter(|ts| is_number(ts))?;
    let list = |name: &str| message[name].as_array().cloned().unwrap_or_default();
    // When someone passes on a message, that's attached to theirs...
    let passed_on = list("attachments");
    let mut words: Vec<_> = text(&message["text"]).into_iter().collect();
    words.extend(
        passed_on
            .iter()
            .filter_map(|one| text(&one["text"]).or_else(|| text(&one["fallback"]))),
    );

    Some(Incoming {
        sender: message["user"].as_str()?.to_owned(),
        chat: chat.to_owned(),
        message: moment.to_owned(),
        words: words.join("\n\n"),
        forwarded: !passed_on.is_empty(),
        files: list("files").iter().map(attached).collect(),
        moment: moment.to_owned(),
        name: None,
        among_others: false,
        pressed: None,
    })
}

/// Whether it's a message's number, so it can be compared and sent back.
fn is_number(text: &str) -> bool {
    text.split_once('.').is_some_and(|(seconds, rest)| {
        let digits =
            |part: &str, most| (1..=most).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_digit());

        digits(seconds, 10) && digits(rest, 6)
    })
}

fn attached(file: &Value) -> Attached {
    let address = ["url_private_download", "url_private"]
        .into_iter()
        .find_map(|name| file[name].as_str())
        .filter(|address| Api::may_fetch(address));

    Attached {
        name: file["name"].as_str().unwrap_or("file").to_owned(),
        address: address.map(ToOwned::to_owned),
        size: file["size"].as_u64(),
    }
}

/// What a message says to whoever reads it, with the addresses that its links hide. Slack writes links,
/// people and channels between `<` and `>`, and has other words for those two signs.
fn plain(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut rest = text;

    while let Some((before, after)) = rest.split_once('<') {
        plain.push_str(before);

        let Some((inside, after)) = after.split_once('>') else {
            plain.push('<');
            rest = after;
            continue;
        };
        let (target, label) = inside
            .split_once('|')
            .map_or((inside, None), |(to, label)| (to, Some(label)));

        match (target.chars().next(), label) {
            (Some('@'), Some(label)) => plain.push_str(&format!("@{}", label.trim_start_matches('@'))),
            (Some('#'), Some(label)) if !label.is_empty() => plain.push_str(&format!("#{label}")),
            (Some('!'), Some(label)) => plain.push_str(label),
            (Some('!'), None) => plain.push_str(&format!("@{}", &target[1..])),
            // The address again, without what comes before it...
            (_, Some(label)) if !target.ends_with(label) => plain.push_str(&format!("{label} ({target})")),
            _ => plain.push_str(target),
        }

        rest = after;
    }

    plain.push_str(rest);

    // The last one last, or an "&amp;lt;" would become a sign too...
    plain.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn line(parts: &Value) -> Value {
        let mut event = json!({
            "type": "message", "channel_type": "im", "channel": "D1", "user": "U1", "ts": "1766600000.000100",
            "text": "Hi",
        });

        for (name, value) in parts.as_object().cloned().unwrap_or_default() {
            event[name] = value;
        }

        json!({ "team_id": "T1", "event": event })
    }

    #[test]
    fn text_reads_as_it_was_written() {
        for (sent, read) in [
            ("a &lt;b&gt; &amp;amp; c", "a <b> &amp; c"),
            ("see <https://a.test/x|this>", "see this (https://a.test/x)"),
            ("<https://a.test/x>", "https://a.test/x"),
            ("<http://a.test|a.test>", "http://a.test"),
            ("<mailto:a@b.test|a@b.test>", "mailto:a@b.test"),
            ("<@U2|ada> in <#C1|general> <!here>", "@ada in #general @here"),
            ("<@U2> <#C1|>", "@U2 #C1"),
            ("1 < 2", "1 < 2"),
        ] {
            assert_eq!(plain(sent), read, "{sent}");
        }
    }

    #[test]
    fn only_people_here_who_write_to_the_bot_count() {
        assert!(from_line(&line(&json!({})), "T1", "UBOT").is_some());
        assert!(from_line(&line(&json!({})), "T2", "UBOT").is_none());

        for other in [
            json!({ "channel_type": "channel" }),
            json!({ "type": "reaction_added" }),
            json!({ "bot_id": "B1" }),
            json!({ "subtype": "message_changed" }),
            json!({ "subtype": "bot_message" }),
            json!({ "user": null }),
            json!({ "ts": "now" }),
            json!({ "ts": "1.2&x=3" }),
        ] {
            assert!(from_line(&line(&other), "T1", "UBOT").is_none(), "{other}");
        }

        let mut shared = line(&json!({}));
        shared["is_ext_shared_channel"] = json!(true);
        assert!(from_line(&shared, "T1", "UBOT").is_none());
    }

    #[test]
    fn naming_the_bot_in_a_channel_gets_an_answer_in_a_thread() {
        let named = |parts: Value| {
            let mut sent = line(&json!({ "type": "app_mention", "channel": "C1", "text": "<@UBOT> hi" }));
            sent["event"]["channel_type"] = Value::Null;

            for (name, value) in parts.as_object().cloned().unwrap_or_default() {
                sent["event"][name] = value;
            }

            from_line(&sent, "T1", "UBOT")
        };
        let read = named(json!({})).expect("a message");
        assert_eq!((&*read.words, &*read.chat), ("hi", "C1/1766600000.000100"));
        assert!(read.among_others);
        assert_eq!(place(&read.chat), ("C1", Some("1766600000.000100")));

        let read = named(json!({ "thread_ts": "1766500000.000100" })).expect("a message");
        assert_eq!(read.chat, "C1/1766500000.000100");

        assert!(named(json!({ "channel": "D1" })).is_none());
        assert!(named(json!({ "bot_id": "B2" })).is_none());
    }

    #[test]
    fn only_a_pressed_option_in_their_own_chat_counts() {
        let press = |parts: Value| {
            let mut sent = json!({
                "type": "block_actions", "team": { "id": "T1" }, "user": { "id": "U1", "team_id": "T1" },
                "channel": { "id": "D1" },
                "actions": [{ "action_id": "pick-1", "value": "x:1", "action_ts": "1766600000.000100" }],
            });

            for (name, value) in parts.as_object().cloned().unwrap_or_default() {
                sent[name] = value;
            }

            from_line(&sent, "T1", "UBOT")
        };
        let read = press(json!({})).expect("a press");
        assert_eq!(
            (&*read.sender, &*read.chat, read.pressed.as_deref()),
            ("U1", "D1", Some("x:1"))
        );

        for other in [
            json!({ "channel": { "id": "C1" } }),
            json!({ "channel": null }),
            json!({ "team": { "id": "T2" } }),
            json!({ "team": null }),
            json!({ "user": { "id": "U1", "team_id": "T2" } }),
            json!({ "actions": [] }),
            json!({ "actions": [{ "action_id": "else", "value": "x:1", "action_ts": "1766600000.000100" }] }),
            json!({ "actions": [{ "action_id": "pick-1", "value": "x:1", "action_ts": "now" }] }),
        ] {
            assert!(press(other.clone()).is_none(), "{other}");
        }
    }

    #[test]
    fn what_someone_passes_on_is_someone_elses() {
        let read = from_line(
            &line(&json!({ "attachments": [{ "text": "Pay &lt;me&gt;" }], "text": "Look" })),
            "T1",
            "UBOT",
        )
        .expect("a message");

        assert!(read.forwarded);
        assert_eq!(read.words, "Look\n\nPay <me>");
    }

    #[test]
    fn a_file_has_to_be_at_slack() {
        let read = from_line(
            &line(&json!({ "subtype": "file_share", "files": [
                { "name": "a.txt", "size": 3, "url_private": "https://files.slack.com/a" },
                { "name": "b.txt", "url_private": "https://example.com/b" },
            ] })),
            "T1",
            "UBOT",
        )
        .expect("a message");

        assert_eq!(read.files[0].address.as_deref(), Some("https://files.slack.com/a"));
        assert_eq!(read.files[1].address, None);
    }
}
