use serde::Deserialize;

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

/// A button someone pressed.
#[derive(Debug, Deserialize)]
pub struct Press {
    pub id: String,
    pub from: Person,
    pub data: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct Message {
    pub from: Option<Person>,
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
    /// Who sent it, if that's a person in a chat of their own with the bot.
    pub fn sender(&self) -> Option<&Person> {
        self.from
            .as_ref()
            .filter(|from| !from.is_bot && self.chat.kind == "private" && self.chat.id == from.id)
    }

    /// Whether someone else may have written it. Another bot can write a message for its sender.
    pub fn is_forwarded(&self) -> bool {
        self.forward_origin.is_some() || self.via_bot.is_some()
    }

    /// What it says, with the addresses that its links hide.
    pub fn words(&self) -> String {
        match (&self.text, &self.caption) {
            (Some(text), _) => with_addresses(text, &self.entities),
            (None, Some(caption)) => with_addresses(caption, &self.caption_entities),
            (None, None) => String::new(),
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

    #[test]
    fn what_someone_else_wrote_is_forwarded() {
        assert!(!message(json!({ "text": "hi" })).is_forwarded());
        assert!(message(json!({ "forward_origin": { "type": "hidden_user" } })).is_forwarded());
        assert!(message(json!({ "via_bot": { "id": 1 } })).is_forwarded());
    }
}
