use laravel::db;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::form_urlencoded;

const MAX_WORDS: usize = 10;

const MAX_CHARS: usize = 200;

/// Words or phrases that an event has to hold before it starts a routine. One of them is enough, and
/// without any, every event does.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, db::Json)]
pub struct Words(pub Vec<String>);

impl Words {
    /// The words as someone wrote them down, or why they can't be used.
    pub fn read(written: &[String]) -> Result<Self, &'static str> {
        let mut words: Vec<String> = Vec::new();

        for word in written.iter().map(|word| word.trim()).filter(|word| !word.is_empty()) {
            if word.chars().count() > MAX_CHARS {
                return Err("Keep each of these words or phrases under 200 characters.");
            }

            if !words.iter().any(|known| known == word) {
                words.push(word.to_owned());
            }
        }

        if words.len() > MAX_WORDS {
            return Err("A routine can have 10 of these words or phrases.");
        }

        Ok(Self(words))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether an event may start the routine. Upper and lower case are the same, and a word may be
    /// part of a longer one.
    pub fn fit(&self, body: &[u8]) -> bool {
        if self.is_empty() {
            return true;
        }

        let text = readable(body).to_lowercase();

        self.0.iter().any(|word| text.contains(&word.to_lowercase()))
    }
}

/// A body as it was sent, and below that what it says without the escapes of JSON or a form. `café`
/// may be on its way as `caf\u00e9` or `caf%C3%A9`.
fn readable(body: &[u8]) -> String {
    let mut text = String::from_utf8_lossy(body).into_owned();

    if let Ok(value) = serde_json::from_slice::<Value>(body) {
        add_texts(&value, &mut text);
    } else {
        for (name, value) in form_urlencoded::parse(body) {
            text.push('\n');
            text.push_str(&name);
            text.push('\n');
            text.push_str(&value);
        }
    }

    text
}

fn add_texts(value: &Value, text: &mut String) {
    match value {
        Value::String(value) => {
            text.push('\n');
            text.push_str(value);
        }
        Value::Array(values) => values.iter().for_each(|value| add_texts(value, text)),
        Value::Object(fields) => fields.values().for_each(|value| add_texts(value, text)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(words: &[&str]) -> Words {
        Words(words.iter().map(|&word| word.to_owned()).collect())
    }

    #[test]
    fn one_of_the_words_is_enough() {
        let urgent = words(&["urgent", "Server is down"]);

        assert!(urgent.fit(br#"{"title":"URGENT: help"}"#));
        assert!(urgent.fit(b"the server IS down again"));
        assert!(!urgent.fit(br#"{"title":"Server is up"}"#));
        assert!(!urgent.fit(b""));
        assert!(Words::default().fit(b""));
    }

    #[test]
    fn escapes_do_not_hide_a_word() {
        let cafe = words(&["CAFÉ \"Nord\""]);

        assert!(cafe.fit(br#"{"at":{"names":["caf\u00e9 \"nord\""]}}"#));
        assert!(cafe.fit(b"name=caf%C3%A9+%22nord%22"));
        assert!(!cafe.fit(b"\xff\xfe"));
    }

    #[test]
    fn words_are_tidied_and_have_a_limit() {
        let written = |words: &[&str]| words.iter().map(|&word| word.to_owned()).collect::<Vec<_>>();

        assert_eq!(Words::read(&written(&[" a ", "", "a", "b"])), Ok(words(&["a", "b"])));
        assert!(Words::read(&["x".repeat(201)]).is_err());
        assert!(Words::read(&(0..11).map(|word| word.to_string()).collect::<Vec<_>>()).is_err());
    }
}
