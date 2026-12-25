//! What Twilio and this server say to each other while someone is on the phone. The sound is G.711 (µ-law, 8 kHz)
//! in base64, and the voice models take and give it like that, so nothing here has to change it.

use serde_json::{Value, json};

/// Something that comes from the phone.
#[derive(Debug, PartialEq, Eq)]
pub enum FromPhone {
    /// The line is open. Nothing counts before this, and only with the right token.
    Open {
        stream: String,
        sid: String,
        call: String,
        token: String,
    },
    /// What the other side says.
    Sound(String),
    /// Everything up to this mark was played.
    Played(String),
    Closed,
}

/// Read what came in, if it matters.
pub fn read(text: &str) -> Option<FromPhone> {
    let said: Value = serde_json::from_str(text).ok()?;
    let word = |value: &Value| value.as_str().map(ToOwned::to_owned);

    match said["event"].as_str()? {
        "start" => {
            let start = &said["start"];

            Some(FromPhone::Open {
                stream: word(&start["streamSid"])?,
                sid: word(&start["callSid"])?,
                call: word(&start["customParameters"]["call"])?,
                token: word(&start["customParameters"]["token"])?,
            })
        }
        // It could also send what we said ourselves...
        "media" if said["media"]["track"].as_str().is_none_or(|track| track == "inbound") => {
            word(&said["media"]["payload"]).map(FromPhone::Sound)
        }
        "mark" => word(&said["mark"]["name"]).map(FromPhone::Played),
        "stop" => Some(FromPhone::Closed),
        _ => None,
    }
}

/// Play this to the other side.
pub fn sound(stream: &str, sound: &str) -> String {
    json!({ "event": "media", "streamSid": stream, "media": { "payload": sound } }).to_string()
}

/// Press these keys, after what's still being played.
pub fn keys(stream: &str, keys: &str) -> String {
    json!({ "event": "dtmf", "streamSid": stream, "dtmf": { "digits": keys } }).to_string()
}

/// Say so once everything until here was played.
pub fn mark(stream: &str, name: &str) -> String {
    json!({ "event": "mark", "streamSid": stream, "mark": { "name": name } }).to_string()
}

/// Forget what wasn't played yet, because the other side began to speak.
pub fn hush(stream: &str) -> String {
    json!({ "event": "clear", "streamSid": stream }).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_phone_sends_is_read() {
        let open = json!({
            "event": "start",
            "start": {
                "streamSid": "MZ1",
                "callSid": "CA1",
                "customParameters": { "call": "7", "token": "secret" },
            },
        });

        assert_eq!(
            read(&open.to_string()),
            Some(FromPhone::Open {
                stream: "MZ1".to_owned(),
                sid: "CA1".to_owned(),
                call: "7".to_owned(),
                token: "secret".to_owned(),
            })
        );

        for (said, expected) in [
            (
                json!({ "event": "media", "media": { "track": "inbound", "payload": "//8=" } }),
                Some(FromPhone::Sound("//8=".to_owned())),
            ),
            (
                json!({ "event": "media", "media": { "track": "outbound", "payload": "//8=" } }),
                None,
            ),
            (
                json!({ "event": "mark", "mark": { "name": "3" } }),
                Some(FromPhone::Played("3".to_owned())),
            ),
            (json!({ "event": "stop" }), Some(FromPhone::Closed)),
            (json!({ "event": "connected" }), None),
            // Without a token, nobody is let in...
            (
                json!({ "event": "start", "start": { "streamSid": "MZ1", "callSid": "CA1" } }),
                None,
            ),
        ] {
            assert_eq!(read(&said.to_string()), expected, "{said}");
        }

        assert_eq!(read("not json"), None);
    }
}
