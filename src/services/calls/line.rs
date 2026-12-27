//! What a phone company and this server say to each other while someone is on the phone. The sound is G.711 (µ-law,
//! 8 kHz) in base64, and the voice models take and give it like that, so nothing here has to change it.

use std::collections::VecDeque;
use std::time::Duration;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use serde_json::{Value, json};
use tokio::time::Instant;

use super::tones;

/// One second of the sound on a phone line, in bytes.
const BYTES_A_SECOND: u32 = 8_000;
/// How long sound takes to get from us to someone's ear.
const ON_ITS_WAY: Duration = Duration::from_millis(300);

/// Something that comes from the phone.
#[derive(Debug, PartialEq, Eq)]
pub enum FromPhone {
    /// The line is open. Nothing counts before this.
    Open(Opened),
    /// What the other side says.
    Sound(String),
    /// Everything up to this mark was played.
    Played(String),
    Closed,
}

/// What a line shows first.
#[derive(Debug, PartialEq, Eq)]
pub enum Opened {
    /// It names the call that it's for, and only the right token opens it.
    Named { sid: String, call: String, token: String },
    /// 46elks only says who is on it.
    Unnamed { sid: String, from: String, to: String },
}

/// Something that goes to the phone.
#[derive(Debug, PartialEq, Eq)]
pub enum ToPhone {
    /// Play this to the other side.
    Sound(String),
    /// Press these keys, after what's still being played.
    Keys(String),
    /// Say so once everything until here was played.
    Mark(String),
    /// Forget what wasn't played yet, because the other side began to speak.
    Hush,
}

/// How long a piece of sound takes to play.
pub fn lasts(sound: &str) -> Duration {
    let padding = sound.bytes().rev().take_while(|byte| *byte == b'=').count();
    let bytes = (sound.len() / 4 * 3).saturating_sub(padding);

    Duration::from_secs(1) * u32::try_from(bytes).unwrap_or(u32::MAX) / BYTES_A_SECOND
}

/// How each of them speaks on a line.
pub enum Wire {
    Twilio {
        stream: String,
    },
    /// It keeps the address as we wrote it, so what the line is for is in there.
    Telnyx {
        call: String,
        token: String,
        clock: Clock,
    },
    Elks(Clock),
}

/// When what we sent will have been played. 46elks can tell too, but not for which mark, and not what becomes of
/// that once the rest of the sound was taken back.
#[derive(Default)]
pub struct Clock {
    plays_until: Option<Instant>,
    /// When the last key that we pressed was heard. Before that, nothing is taken back.
    presses_until: Option<Instant>,
    marks: VecDeque<(Instant, String)>,
}

impl Clock {
    fn play(&mut self, sound: &str) {
        let now = Instant::now();
        let from = self.plays_until.map_or(now, |until| until.max(now));
        self.plays_until = Some(from + lasts(sound));
    }

    fn press(&mut self, sound: &str) {
        self.play(sound);
        self.presses_until = self.plays_until.map(|until| until + ON_ITS_WAY);
    }

    fn is_pressing(&self) -> bool {
        self.presses_until.is_some_and(|until| until > Instant::now())
    }

    fn mark(&mut self, name: String) {
        let now = Instant::now();
        let at = self.plays_until.map_or(now, |until| until.max(now));
        self.marks.push_back((at + ON_ITS_WAY, name));
    }

    /// Like the others, it calls everything played that nobody will hear any more.
    fn hush(&mut self) {
        self.plays_until = None;
        self.presses_until = None;
        let now = Instant::now();

        for (at, _) in &mut self.marks {
            *at = now;
        }
    }
}

impl Wire {
    pub const fn twilio() -> Self {
        Self::Twilio { stream: String::new() }
    }

    pub fn telnyx(call: String, token: String) -> Self {
        Self::Telnyx {
            call,
            token,
            clock: Clock::default(),
        }
    }

    pub fn elks() -> Self {
        Self::Elks(Clock::default())
    }

    /// Read what came in, if it matters.
    pub fn read(&mut self, text: &str) -> Option<FromPhone> {
        let said: Value = serde_json::from_str(text).ok()?;

        match self {
            Self::Twilio { stream } => {
                if said["event"] == "start" {
                    let start = &said["start"];
                    *stream = word(&start["streamSid"])?;

                    return Some(FromPhone::Open(Opened::Named {
                        sid: word(&start["callSid"])?,
                        call: word(&start["customParameters"]["call"])?,
                        token: word(&start["customParameters"]["token"])?,
                    }));
                }

                stream_event(&said)
            }
            Self::Telnyx { call, token, .. } => {
                if said["event"] == "start" {
                    return Some(FromPhone::Open(Opened::Named {
                        sid: word(&said["start"]["call_control_id"])?,
                        call: call.clone(),
                        token: token.clone(),
                    }));
                }

                stream_event(&said)
            }
            Self::Elks(_) => match said["t"].as_str()? {
                "hello" => Some(FromPhone::Open(Opened::Unnamed {
                    sid: word(&said["callid"])?,
                    from: word(&said["from"]).unwrap_or_default(),
                    to: word(&said["to"]).unwrap_or_default(),
                })),
                "audio" => word(&said["data"]).map(FromPhone::Sound),
                "bye" => Some(FromPhone::Closed),
                _ => None,
            },
        }
    }

    /// What has to be said before anything is heard.
    pub fn greeting(&self) -> Vec<String> {
        match self {
            Self::Twilio { .. } | Self::Telnyx { .. } => Vec::new(),
            Self::Elks(_) => ["listening", "sending"]
                .map(|which| json!({ "t": which, "format": "ulaw" }).to_string())
                .into(),
        }
    }

    /// Put it as they take it.
    pub fn write(&mut self, message: ToPhone) -> Vec<String> {
        match self {
            Self::Twilio { stream } => vec![
                match message {
                    ToPhone::Sound(sound) => {
                        json!({ "event": "media", "streamSid": stream, "media": { "payload": sound } })
                    }
                    ToPhone::Keys(keys) => {
                        json!({ "event": "dtmf", "streamSid": stream, "dtmf": { "digits": keys } })
                    }
                    ToPhone::Mark(name) => {
                        json!({ "event": "mark", "streamSid": stream, "mark": { "name": name } })
                    }
                    ToPhone::Hush => json!({ "event": "clear", "streamSid": stream }),
                }
                .to_string(),
            ],
            Self::Telnyx { clock, .. } => match message {
                ToPhone::Sound(sound) => {
                    clock.play(&sound);

                    vec![telnyx_sound(&sound)]
                }
                ToPhone::Keys(keys) => {
                    let sound = sound_of(&keys);
                    clock.press(&sound);

                    vec![telnyx_sound(&sound)]
                }
                ToPhone::Mark(name) => vec![json!({ "event": "mark", "mark": { "name": name } }).to_string()],
                // A menu that goes on speaking would swallow the keys...
                ToPhone::Hush if clock.is_pressing() => Vec::new(),
                ToPhone::Hush => {
                    clock.hush();

                    vec![json!({ "event": "clear" }).to_string()]
                }
            },
            Self::Elks(clock) => match message {
                ToPhone::Sound(sound) => {
                    clock.play(&sound);

                    vec![elks_sound(&sound)]
                }
                ToPhone::Keys(keys) => {
                    let sound = sound_of(&keys);
                    clock.press(&sound);

                    vec![elks_sound(&sound)]
                }
                ToPhone::Mark(name) => {
                    clock.mark(name);

                    Vec::new()
                }
                ToPhone::Hush if clock.is_pressing() => Vec::new(),
                ToPhone::Hush => elks_hush(clock),
            },
        }
    }

    /// When the next mark is due, if nobody else says so.
    pub fn next_mark(&self) -> Option<Instant> {
        match self {
            Self::Twilio { .. } | Self::Telnyx { .. } => None,
            Self::Elks(clock) => clock.marks.front().map(|(at, _)| *at),
        }
    }

    /// The mark that's due.
    pub fn take_mark(&mut self) -> Option<FromPhone> {
        match self {
            Self::Twilio { .. } | Self::Telnyx { .. } => None,
            Self::Elks(clock) => clock.marks.pop_front().map(|(_, name)| FromPhone::Played(name)),
        }
    }

    /// How to hang up, where closing the line isn't enough. They say so too once that's done.
    pub fn goodbye(&mut self) -> Vec<String> {
        let Self::Elks(clock) = self else {
            return Vec::new();
        };
        let is_speaking = clock.plays_until.is_some_and(|until| until > Instant::now());
        // It would play everything first...
        let mut last = if is_speaking { elks_hush(clock) } else { Vec::new() };
        last.push(json!({ "t": "bye" }).to_string());

        last
    }
}

/// Keys as sound, for whoever can't press them. Only Twilio can.
fn sound_of(keys: &str) -> String {
    BASE64_STANDARD.encode(tones::of(keys))
}

fn telnyx_sound(sound: &str) -> String {
    json!({ "event": "media", "media": { "payload": sound } }).to_string()
}

fn elks_sound(sound: &str) -> String {
    json!({ "t": "audio", "data": sound }).to_string()
}

fn elks_hush(clock: &mut Clock) -> Vec<String> {
    clock.hush();

    // It takes no more sound after the first until it's told that some comes...
    vec![
        json!({ "t": "interrupt" }).to_string(),
        json!({ "t": "sending", "format": "ulaw" }).to_string(),
    ]
}

fn word(value: &Value) -> Option<String> {
    value.as_str().map(ToOwned::to_owned)
}

/// What Twilio and Telnyx say alike.
fn stream_event(said: &Value) -> Option<FromPhone> {
    match said["event"].as_str()? {
        // It could also send what we said ourselves...
        "media" if said["media"]["track"].as_str().is_none_or(|track| track == "inbound") => {
            word(&said["media"]["payload"]).map(FromPhone::Sound)
        }
        "mark" => word(&said["mark"]["name"]).map(FromPhone::Played),
        "stop" => Some(FromPhone::Closed),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn telnyx() -> Wire {
        Wire::telnyx("7".to_owned(), "secret".to_owned())
    }

    fn named(sid: &str) -> Option<FromPhone> {
        Some(FromPhone::Open(Opened::Named {
            sid: sid.to_owned(),
            call: "7".to_owned(),
            token: "secret".to_owned(),
        }))
    }

    #[test]
    fn what_the_phone_sends_is_read() {
        let twilio = json!({
            "event": "start",
            "start": {
                "streamSid": "MZ1",
                "callSid": "CA1",
                "customParameters": { "call": "7", "token": "secret" },
            },
        });
        let theirs = json!({ "event": "start", "stream_id": "32DE", "start": { "call_control_id": "v3:a" } });

        assert_eq!(Wire::twilio().read(&twilio.to_string()), named("CA1"));
        assert_eq!(telnyx().read(&theirs.to_string()), named("v3:a"));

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
        ] {
            assert_eq!(Wire::twilio().read(&said.to_string()), expected, "{said}");
            assert_eq!(telnyx().read(&said.to_string()), expected, "{said}");
        }

        // Without a token, nobody is let in...
        let without = json!({ "event": "start", "start": { "streamSid": "MZ1", "callSid": "CA1" } });
        assert_eq!(Wire::twilio().read(&without.to_string()), None);
        assert_eq!(Wire::twilio().read("not json"), None);
    }

    #[test]
    fn elks_says_who_is_on_the_line() {
        let mut wire = Wire::elks();
        let hello = json!({ "t": "hello", "callid": "c1", "from": "+4670", "to": "+4600" });

        assert_eq!(
            wire.read(&hello.to_string()),
            Some(FromPhone::Open(Opened::Unnamed {
                sid: "c1".to_owned(),
                from: "+4670".to_owned(),
                to: "+4600".to_owned(),
            }))
        );
        assert_eq!(
            wire.read(r#"{"t":"audio","data":"//8="}"#),
            Some(FromPhone::Sound("//8=".to_owned()))
        );
        assert_eq!(
            wire.read(r#"{"t":"bye","reason":"hangup","message":"gone"}"#),
            Some(FromPhone::Closed)
        );
        assert_eq!(
            wire.greeting(),
            [
                r#"{"t":"listening","format":"ulaw"}"#,
                r#"{"t":"sending","format":"ulaw"}"#
            ]
        );
    }

    #[test]
    fn keys_are_heard_where_nobody_can_press_them() {
        let pressed = Wire::Twilio {
            stream: "MZ1".to_owned(),
        }
        .write(ToPhone::Keys("12".to_owned()));
        assert!(pressed[0].contains(r#""digits":"12""#));

        assert!(telnyx().write(ToPhone::Keys("12".to_owned()))[0].contains("payload"));
        assert!(Wire::elks().write(ToPhone::Keys("12".to_owned()))[0].contains("audio"));
    }

    #[tokio::test(start_paused = true)]
    async fn a_menu_that_speaks_does_not_swallow_the_keys() {
        for mut wire in [telnyx(), Wire::elks()] {
            wire.write(ToPhone::Sound(BASE64_STANDARD.encode([0xff; 8_000])));
            wire.write(ToPhone::Keys("12".to_owned()));
            assert_eq!(wire.write(ToPhone::Hush), Vec::<String>::new());

            // They're heard after the second before them...
            tokio::time::sleep(Duration::from_millis(1_400)).await;
            assert_eq!(wire.write(ToPhone::Hush), Vec::<String>::new());
            tokio::time::sleep(Duration::from_millis(400)).await;
            wire.write(ToPhone::Sound(BASE64_STANDARD.encode([0xff; 8_000])));
            assert!(!wire.write(ToPhone::Hush).is_empty());
        }

        // Whoever hangs up doesn't wait for them...
        let mut wire = Wire::elks();
        wire.write(ToPhone::Keys("12".to_owned()));
        assert!(wire.goodbye()[0].contains("interrupt"));
    }

    #[tokio::test(start_paused = true)]
    async fn a_mark_is_due_once_the_sound_before_it_was_played() {
        let mut wire = Wire::elks();
        let second = BASE64_STANDARD.encode([0xff; 8_000]);
        let start = Instant::now();

        wire.write(ToPhone::Sound(second.clone()));
        assert_eq!(wire.write(ToPhone::Mark("a".to_owned())), Vec::<String>::new());
        wire.write(ToPhone::Sound(second));
        wire.write(ToPhone::Mark("b".to_owned()));
        assert_eq!(wire.next_mark(), Some(start + Duration::from_secs(1) + ON_ITS_WAY));
        assert_eq!(wire.take_mark(), Some(FromPhone::Played("a".to_owned())));

        // Nobody hears the rest...
        assert_eq!(wire.write(ToPhone::Hush).len(), 2);
        assert_eq!(wire.next_mark(), Some(start));
        assert_eq!(wire.take_mark(), Some(FromPhone::Played("b".to_owned())));
        assert_eq!(wire.next_mark(), None);
        assert_eq!(wire.goodbye(), [r#"{"t":"bye"}"#]);
    }
}
