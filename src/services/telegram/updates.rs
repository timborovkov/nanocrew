use serde::Deserialize;
use serde_json::Value;

use crate::services::chat_text::without_name;

/// Something that happened in Telegram. Strangers can cause any of it.
#[derive(Debug, Deserialize)]
pub struct Update {
    pub message: Option<Message>,
    pub callback_query: Option<Press>,
}

#[derive(Debug, Deserialize)]
pub struct Person {
    pub id: i64,
    #[serde(default)]
    pub is_bot: bool,
    #[serde(default)]
    pub first_name: String,
    pub last_name: Option<String>,
    pub username: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Chat {
    pub id: i64,
    #[serde(rename = "type")]
    pub kind: String,
}

/// Where to answer someone. Saved with their message as text, because the answer comes much later.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub chat_id: i64,
    /// The message to answer in a group, so everyone sees who it's for.
    pub message_id: Option<i64>,
    /// The topic it's in, for a group that has some.
    pub topic_id: Option<i64>,
}

impl Place {
    /// A private chat.
    pub const fn alone(chat_id: i64) -> Self {
        Self {
            chat_id,
            message_id: None,
            topic_id: None,
        }
    }

    pub fn written(self) -> String {
        let number = |id: Option<i64>| id.unwrap_or_default();

        format!("{}:{}:{}", self.chat_id, number(self.message_id), number(self.topic_id))
    }

    pub fn read(text: &str) -> Option<Self> {
        let mut numbers = text.split(':').map(|part| part.parse::<i64>().ok());
        let mut next = || numbers.next().flatten();

        Some(Self {
            chat_id: next()?,
            message_id: next().filter(|id| *id > 0),
            topic_id: next().filter(|id| *id > 0),
        })
    }
}

/// A button someone pressed.
#[derive(Debug, Deserialize)]
pub struct Press {
    pub id: String,
    pub from: Person,
    pub data: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Message {
    #[serde(default)]
    message_id: i64,
    pub from: Option<Person>,
    /// The group or channel that someone writes as, which hides who they are.
    sender_chat: Option<serde::de::IgnoredAny>,
    /// What the bot is called, if this is from a group and meant for it. `note_name` writes it down, never Telegram.
    called: Option<String>,
    reply_to_message: Option<Box<Message>>,
    message_thread_id: Option<i64>,
    #[serde(default)]
    is_topic_message: bool,
    pub chat: Chat,
    text: Option<String>,
    #[serde(default)]
    entities: Vec<Entity>,
    caption: Option<String>,
    #[serde(default)]
    caption_entities: Vec<Entity>,
    pub media_group_id: Option<String>,
    forward_origin: Option<serde::de::IgnoredAny>,
    via_bot: Option<serde::de::IgnoredAny>,
    #[serde(default)]
    photo: Vec<Sent>,
    document: Option<Sent>,
    video: Option<Sent>,
    audio: Option<Sent>,
    voice: Option<Voice>,
}

#[derive(Debug, Deserialize)]
struct Entity {
    #[serde(rename = "type")]
    kind: String,
    offset: usize,
    length: usize,
    url: Option<String>,
    user: Option<Person>,
}

#[derive(Debug, Clone, Deserialize)]
struct Sent {
    file_id: String,
    file_size: Option<u64>,
    file_name: Option<String>,
}

/// Something someone said into their phone, which still has to be fetched.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct Voice {
    pub file_id: String,
    pub file_size: Option<u64>,
    /// How many seconds it takes.
    #[serde(default)]
    pub duration: u32,
}

/// A file someone sent, which still has to be fetched.
#[derive(Debug, PartialEq, Eq)]
pub struct Attached {
    pub id: String,
    pub name: String,
    pub size: Option<u64>,
}

impl Person {
    /// What to call them in the settings. They chose it themselves.
    pub fn name(&self) -> String {
        let name = match (&self.username, &self.last_name) {
            (Some(username), _) => format!("@{username}"),
            (None, Some(last)) => format!("{} {last}", self.first_name),
            (None, None) => self.first_name.clone(),
        };

        name.chars().filter(|char| !char.is_control()).take(80).collect()
    }
}

impl Message {
    /// Who sent it, if that's a person in a chat of their own with the bot, or one who wrote to it in a group.
    pub fn sender(&self) -> Option<&Person> {
        self.from.as_ref().filter(|from| {
            let is_alone = self.chat.kind == "private" && self.chat.id == from.id;

            !from.is_bot && self.sender_chat.is_none() && (is_alone || self.is_among_others())
        })
    }

    pub fn is_among_others(&self) -> bool {
        self.is_in_group() && self.called.is_some()
    }

    fn is_in_group(&self) -> bool {
        matches!(self.chat.kind.as_str(), "group" | "supergroup")
    }

    /// Where to answer it.
    pub fn place(&self) -> Place {
        if !self.is_in_group() {
            return Place::alone(self.chat.id);
        }

        Place {
            chat_id: self.chat.id,
            message_id: Some(self.message_id),
            topic_id: self.message_thread_id.filter(|_| self.is_topic_message),
        }
    }

    /// Whether it's meant for this bot: it names it, or answers something it said.
    fn is_for(&self, bot: i64, name: &str) -> bool {
        let answers = self
            .reply_to_message
            .as_ref()
            .and_then(|answered| answered.from.as_ref())
            .is_some_and(|from| from.id == bot);
        let (text, entities) = match (&self.text, &self.caption) {
            (Some(text), _) => (text.as_str(), &self.entities),
            (None, Some(caption)) => (caption.as_str(), &self.caption_entities),
            (None, None) => return answers,
        };
        let command = entities
            .iter()
            .find(|entity| entity.kind == "bot_command" && entity.offset == 0)
            .and_then(|entity| entity.words(text)?.split_once('@').map(|(_, name)| name.to_owned()));

        // A command for another bot is none for this one, whatever it answers...
        if let Some(meant) = command {
            return meant.eq_ignore_ascii_case(name);
        }

        answers
            || entities.iter().any(|entity| match entity.kind.as_str() {
                "mention" => entity
                    .words(text)
                    .and_then(|words| words.strip_prefix('@').map(|called| called.eq_ignore_ascii_case(name)))
                    .unwrap_or_default(),
                "text_mention" => entity.user.as_ref().is_some_and(|user| user.id == bot),
                _ => false,
            })
    }

    /// What someone else wrote in a group that this answers.
    pub fn quoted(&self) -> Option<String> {
        let answered = self.reply_to_message.as_ref().filter(|_| self.is_among_others())?;
        let is_bots = answered.from.as_ref().is_some_and(|from| {
            let name = self.called.as_deref().unwrap_or_default();

            from.is_bot
                && from
                    .username
                    .as_deref()
                    .is_some_and(|own| own.eq_ignore_ascii_case(name))
        });

        // The nano knows what it said itself...
        Some(answered.words()).filter(|words| !is_bots && !words.trim().is_empty())
    }

    /// Whether someone else may have written it. Another bot can write a message for its sender.
    pub fn is_forwarded(&self) -> bool {
        self.forward_origin.is_some() || self.via_bot.is_some()
    }

    /// What it says, with the addresses that its links hide.
    pub fn words(&self) -> String {
        let words = match (&self.text, &self.caption) {
            (Some(text), _) => with_addresses(text, &self.entities),
            (None, Some(caption)) => with_addresses(caption, &self.caption_entities),
            (None, None) => String::new(),
        };

        match &self.called {
            Some(name) => without_name(&words, &format!("@{name}")),
            None => words,
        }
    }

    pub fn voice(&self) -> Option<&Voice> {
        self.voice.as_ref()
    }

    pub fn file(&self) -> Option<Attached> {
        // The same photo in several sizes, the largest last...
        if let Some(photo) = self.photo.last() {
            return Some(photo.attached("photo.jpg"));
        }

        let (file, name) = [
            (&self.document, "file"),
            (&self.video, "video.mp4"),
            (&self.audio, "audio.mp3"),
        ]
        .into_iter()
        .find_map(|(file, name)| file.as_ref().map(|file| (file, name)))?;

        Some(file.attached(name))
    }
}

impl Entity {
    /// The part of the text that it's about. Telegram counts in UTF-16 units.
    fn words(&self, text: &str) -> Option<String> {
        let units: Vec<u16> = text.encode_utf16().collect();
        let end = self.offset.checked_add(self.length)?;

        String::from_utf16(units.get(self.offset..end)?).ok()
    }
}

/// Write down what the bot is called in a message from a group that's meant for it. Returns false for one that isn't,
/// which is between the people there and none of our business.
pub fn note_name(update: &mut Value, bot: i64, name: &str) -> bool {
    let Some(sent) = update.get_mut("message").and_then(Value::as_object_mut) else {
        return true;
    };
    sent.remove("called");

    if sent.get("chat").is_some_and(|chat| chat["type"] == "private") {
        return true;
    }

    // One from a group that can't be read may be anyone's...
    let Ok(message) = Message::deserialize(&Value::Object(sent.clone())) else {
        return false;
    };

    let is_for_us = message.is_in_group() && message.is_for(bot, name);

    if is_for_us {
        sent.insert("called".to_owned(), name.into());
    }

    is_for_us
}

impl Sent {
    fn attached(&self, name: &str) -> Attached {
        Attached {
            id: self.file_id.clone(),
            name: self.file_name.clone().unwrap_or_else(|| name.to_owned()),
            size: self.file_size,
        }
    }
}

/// Telegram counts in UTF-16 units.
fn with_addresses(text: &str, entities: &[Entity]) -> String {
    let mut units: Vec<u16> = text.encode_utf16().collect();
    let mut links: Vec<_> = entities
        .iter()
        .filter(|entity| entity.kind == "text_link")
        .filter_map(|entity| Some((entity.offset.checked_add(entity.length)?, entity.url.as_deref()?)))
        .filter(|(end, _)| *end <= units.len())
        .collect();

    // From the end, so the places before it stay right...
    links.sort_by_key(|(end, _)| std::cmp::Reverse(*end));

    for (end, url) in links {
        units.splice(end..end, format!(" ({url})").encode_utf16());
    }

    String::from_utf16_lossy(&units)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn message(parts: serde_json::Value) -> Message {
        let mut message = json!({ "message_id": 1, "chat": { "id": 7, "type": "private" }, "from": { "id": 7 } });

        for (name, value) in parts.as_object().cloned().unwrap_or_default() {
            message[name] = value;
        }

        serde_json::from_value(message).expect("a message")
    }

    #[test]
    fn hidden_addresses_are_written_out() {
        let read = message(json!({
            "text": "😀 see this and that",
            "entities": [
                { "type": "text_link", "offset": 7, "length": 4, "url": "https://a.test/x" },
                { "type": "bold", "offset": 0, "length": 2 },
                { "type": "text_link", "offset": 900, "length": 4, "url": "https://b.test" },
            ],
        }));

        assert_eq!(read.words(), "😀 see this (https://a.test/x) and that");
    }

    #[test]
    fn the_largest_photo_counts() {
        let read = message(json!({
            "caption": "Look",
            "photo": [{ "file_id": "small" }, { "file_id": "large", "file_size": 9 }],
        }));

        assert_eq!(read.words(), "Look");
        assert_eq!(
            read.file(),
            Some(Attached {
                id: "large".into(),
                name: "photo.jpg".into(),
                size: Some(9),
            })
        );
    }

    #[test]
    fn only_people_in_a_chat_of_their_own_count() {
        assert!(message(json!({})).sender().is_some());

        for other in [
            json!({ "chat": { "id": -5, "type": "group" } }),
            json!({ "chat": { "id": 8, "type": "private" } }),
            json!({ "from": { "id": 7, "is_bot": true } }),
            json!({ "from": null }),
        ] {
            assert!(message(other).sender().is_none());
        }
    }

    fn in_group(parts: serde_json::Value) -> Option<Message> {
        let mut update = json!({ "message": {
            "message_id": 5, "chat": { "id": -9, "type": "supergroup" }, "from": { "id": 7 },
        } });

        for (name, value) in parts.as_object().cloned().unwrap_or_default() {
            update["message"][name] = value;
        }

        note_name(&mut update, 1, "crew_bot")
            .then(|| serde_json::from_value(update["message"].take()).expect("a message"))
    }

    #[test]
    fn only_what_is_meant_for_the_bot_counts_in_a_group() {
        let mention = json!([{ "type": "mention", "offset": 3, "length": 9 }]);
        let read = in_group(json!({ "text": "😀 @Crew_Bot hi", "entities": mention })).expect("it names the bot");
        assert!(read.sender().is_some() && read.is_among_others());
        assert_eq!(read.place().written(), "-9:5:0");
        assert_eq!(Place::read("-9:5:0"), Some(read.place()));

        let command = |text: &str| {
            in_group(json!({
                "text": text,
                "entities": [{ "type": "bot_command", "offset": 0, "length": text.len() }],
                "reply_to_message": { "chat": { "id": -9, "type": "supergroup" }, "from": { "id": 1, "is_bot": true } },
            }))
        };
        assert_eq!(command("/help@crew_bot").expect("it's for the bot").words(), "/help");
        assert!(command("/help@other_bot").is_none());
        assert!(command("/help").is_some(), "it answers the bot");

        let about_another = json!({ "text": "@crew_bot see /help@other_bot", "entities": [
            { "type": "mention", "offset": 0, "length": 9 }, { "type": "bot_command", "offset": 14, "length": 15 },
        ] });
        assert!(in_group(about_another).is_some());

        for other in [
            // Nobody knows what this would be...
            json!({ "text": "@crew_bot hi", "entities": "none" }),
            json!({ "text": "Hi all" }),
            json!({ "text": "Hi all", "called": "crew_bot" }),
            json!({ "text": "@other_bot hi", "entities": [{ "type": "mention", "offset": 0, "length": 10 }] }),
            json!({ "text": "/help", "entities": [{ "type": "bot_command", "offset": 0, "length": 5 }] }),
        ] {
            assert!(in_group(other).is_none());
        }

        // Whoever writes as the group doesn't say who they are...
        let hidden = json!({ "text": "@crew_bot hi", "entities": [{ "type": "mention", "offset": 0, "length": 9 }],
            "sender_chat": { "id": -9 } });
        assert!(in_group(hidden).expect("it names the bot").sender().is_none());
    }

    #[test]
    fn what_someone_else_wrote_is_forwarded() {
        assert!(!message(json!({ "text": "hi" })).is_forwarded());
        assert!(message(json!({ "forward_origin": { "type": "hidden_user" } })).is_forwarded());
        assert!(message(json!({ "via_bot": { "id": 1 } })).is_forwarded());
    }
}
