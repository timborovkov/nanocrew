//! Someone calls the number, to talk with their nano. Twilio asks this server what to do with the call, and then
//! opens the same line as for one that a nano makes.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::time::Duration;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use hmac::{Hmac, KeyInit, Mac};
use laravel::http::client;
use laravel::http::client::reqwest::Url;
use serde_json::Value;
use sha1::Sha1;
use tokio::sync::mpsc::{Receiver, Sender};
use tokio::time::{Instant, sleep_until};

use super::line::{self, FromPhone};
use super::talk::Phone;
use super::{escaped, stream};
use crate::services::chat_apps::Refusal;
use crate::services::twilio::Api;
use crate::services::voice::live::{FromPage, ToPage};

/// What a caller types in.
pub const CODE_DIGITS: usize = 6;
/// How long they can take for the next digit, in seconds.
const TYPES_WITHIN: u32 = 10;
/// One second of the sound on a phone line, in bytes.
const BYTES_A_SECOND: u32 = 8_000;
/// How long the last words may take to be heard.
const LAST_WORDS_FOR: Duration = Duration::from_secs(15);
/// The mark after them.
const LAST: &str = "last";

impl Api {
    /// Whether Twilio sent this, to this address with these fields.
    pub fn signed(&self, address: &str, fields: &BTreeMap<String, String>, signature: &str) -> bool {
        let Ok(signature) = BASE64_STANDARD.decode(signature) else {
            return false;
        };
        let mut mac = Hmac::<Sha1>::new_from_slice(self.token().as_bytes()).expect("a key of any length works");
        mac.update(address.as_bytes());

        for (name, value) in fields {
            mac.update(name.as_bytes());
            mac.update(value.as_bytes());
        }

        mac.verify_slice(&signature).is_ok()
    }

    /// Have Twilio ask this address about calls to the number.
    pub async fn answer_at(&self, address: &str) -> Result<(), Refusal> {
        match self.entry().await? {
            Some(number) => self.send_calls_to(&number, address).await,
            None => Err(Refusal::Rejected("the number isn’t in this account".to_owned())),
        }
    }

    /// Don't have it ask this address any more. Whatever else someone set up there stays.
    pub async fn stop_answering_at(&self, address: &str) -> Result<(), Refusal> {
        match self.entry().await? {
            Some(number) if number["voice_url"] == address => self.send_calls_to(&number, "").await,
            _ => Ok(()),
        }
    }

    async fn entry(&self) -> Result<Option<Value>, Refusal> {
        let found = self
            .get("IncomingPhoneNumbers.json", &[("PhoneNumber", self.number())])
            .await?;

        Ok(found["incoming_phone_numbers"].as_array().and_then(|numbers| {
            numbers
                .iter()
                .find(|number| number["phone_number"] == self.number())
                .cloned()
        }))
    }

    async fn send_calls_to(&self, number: &Value, address: &str) -> Result<(), Refusal> {
        let sid = number["sid"]
            .as_str()
            .filter(|sid| is_entry(sid))
            .ok_or(Refusal::Down)?;
        let sent = self
            .ask(client::post(self.to(&format!("IncomingPhoneNumbers/{sid}.json"), &[])?))
            .form([
                ("VoiceUrl", address),
                ("VoiceMethod", "POST"),
                // Either of these would win over the address...
                ("VoiceApplicationSid", ""),
                ("TrunkSid", ""),
            ])
            .send()
            .await;

        crate::services::twilio::read(sent).map(drop)
    }
}

/// It becomes part of an address, so only a real one will do.
fn is_entry(sid: &str) -> bool {
    sid.strip_prefix("PN")
        .is_some_and(|rest| rest.len() == 32 && rest.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

/// What Twilio does with a call next.
#[derive(Debug, PartialEq, Eq)]
pub enum Answer<'a> {
    /// Say this, and hang up.
    Say(&'a str),
    /// Say this, and send what they type to this address.
    AskCode { say: &'a str, then: &'a str },
    /// Open the line.
    Connect { line: &'a Url, token: &'a str },
}

/// The call that a line is for, if it isn't one that a nano makes.
pub const TO_NANO: &str = "nano";

impl Answer<'_> {
    /// As Twilio reads it.
    pub fn twiml(&self) -> String {
        let mut twiml = r#"<?xml version="1.0" encoding="UTF-8"?><Response>"#.to_owned();
        // It's written into memory, which doesn't fail...
        let _ = match self {
            Self::Say(words) => write!(twiml, "<Say>{}</Say><Hangup/>", escaped(words)),
            Self::AskCode { say, then } => write!(
                twiml,
                r#"<Gather input="dtmf" numDigits="{CODE_DIGITS}" timeout="{TYPES_WITHIN}" actionOnEmptyResult="true" method="POST" action="{}"><Say>{}</Say></Gather>"#,
                escaped(then),
                escaped(say),
            ),
            Self::Connect { line, token } => {
                write!(twiml, "<Connect>{}</Connect><Hangup/>", stream(line, TO_NANO, token))
            }
        };
        twiml.push_str("</Response>");

        twiml
    }
}

/// Something that's being said on the phone.
struct Item {
    id: String,
    starts: Instant,
    ends: Instant,
}

/// Carry a talk over the phone, as a page would: play what's said, and tell how much of it was heard. Returns once
/// either side is gone.
pub async fn patch(mut phone: Phone, hears: Sender<FromPage>, mut said: Receiver<ToPage>) {
    let mut items: Vec<Item> = Vec::new();
    let mut gone_at = None;

    loop {
        tokio::select! {
            heard = phone.heard.recv() => match heard {
                // If nobody listens for that long, some of it is lost...
                Some(FromPhone::Sound(sound)) => drop(hears.try_send(FromPage::Sound(sound))),
                Some(FromPhone::Played(mark)) if mark == LAST => return,
                Some(FromPhone::Closed) | None => return,
                Some(FromPhone::Played(_) | FromPhone::Open { .. }) => {}
            },
            message = said.recv(), if gone_at.is_none() => {
                let now = Instant::now();
                let free_at = items.last().map_or(now, |item| item.ends.max(now));

                match message {
                    Some(ToPage::Item { id }) => {
                        items.retain(|item| item.ends > now);
                        items.push(Item { id, starts: free_at, ends: free_at });
                    }
                    Some(ToPage::Sound(sound)) => {
                        // The rest of what was cut off may still come in...
                        let Some(item) = items.last_mut() else { continue };

                        // After a gap, it starts when it comes in...
                        if item.starts == item.ends {
                            item.starts = free_at;
                        }

                        item.ends = free_at + lasts(&sound);
                        phone.send(line::sound(&phone.stream, &sound)).await;
                    }
                    Some(ToPage::Hush) => {
                        for item in std::mem::take(&mut items) {
                            if item.ends > now {
                                let heard = now.saturating_duration_since(item.starts);
                                let ms = u32::try_from(heard.as_millis()).unwrap_or(u32::MAX);
                                let _ = hears.try_send(FromPage::Played { item: item.id, ms });
                            }
                        }

                        phone.send(line::hush(&phone.stream)).await;
                    }
                    Some(ToPage::End { .. }) | None => {
                        phone.send(line::mark(&phone.stream, LAST)).await;
                        gone_at = Some(now + LAST_WORDS_FOR);
                    }
                    Some(ToPage::Ready | ToPage::Line { .. }) => {}
                }
            }
            () = sleep_until(gone_at.unwrap_or_else(Instant::now)), if gone_at.is_some() => return,
        }
    }
}

/// How long a piece of sound takes to play.
fn lasts(sound: &str) -> Duration {
    let padding = sound.bytes().rev().take_while(|byte| *byte == b'=').count();
    let bytes = (sound.len() / 4 * 3).saturating_sub(padding);

    Duration::from_secs(1) * u32::try_from(bytes).unwrap_or(u32::MAX) / BYTES_A_SECOND
}

#[cfg(test)]
mod tests {
    use tokio::sync::mpsc::channel;

    use super::*;
    use crate::services::twilio::Keys;

    #[test]
    fn only_twilio_signs_like_twilio() {
        let api = Api::new(Keys {
            account: String::new(),
            token: "12345".to_owned(),
            number: String::new(),
            since: 0,
        });
        // The example that Twilio tests its own libraries with...
        let address = "https://mycompany.com/myapp.php?foo=1&bar=2";
        let mut fields: BTreeMap<String, String> = [
            ("CallSid", "CA1234567890ABCDE"),
            ("Digits", "1234"),
            ("From", "+14158675309"),
            ("To", "+18005551212"),
            ("Caller", "+14158675309"),
        ]
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .into();
        let signature = "RSOYDt4T1cUTdK1PDd93/VVr8B8=";

        assert!(api.signed(address, &fields, signature));
        assert!(!api.signed("https://mycompany.com/myapp.php", &fields, signature));
        assert!(!api.signed(address, &fields, ""));

        fields.insert("From".to_owned(), "+14158675310".to_owned());
        assert!(!api.signed(address, &fields, signature));
    }

    #[test]
    fn what_twilio_does_cannot_be_written_into() {
        let twiml = Answer::Say("</Say><Dial>1</Dial>").twiml();
        assert!(twiml.contains("<Say>&lt;/Say&gt;&lt;Dial&gt;1&lt;/Dial&gt;</Say><Hangup/>"));

        let ask = Answer::AskCode {
            say: "Hello.",
            then: "https://crew.test/api?a=1&b=2",
        };
        assert!(ask.twiml().contains(r#"action="https://crew.test/api?a=1&amp;b=2""#));
    }

    /// Half a second of sound.
    fn sound() -> String {
        BASE64_STANDARD.encode([0xff; 4_000])
    }

    #[tokio::test(start_paused = true)]
    async fn the_phone_is_a_page_like_any_other() {
        let (rings, heard) = channel(8);
        let (says, mut plays) = channel(8);
        let (hears, mut told) = channel(8);
        let (tells, said) = channel(8);
        let phone = Phone {
            stream: "MZ1".to_owned(),
            heard,
            says,
        };
        let patched = tokio::spawn(patch(phone, hears, said));

        rings
            .send(FromPhone::Sound("aGk=".to_owned()))
            .await
            .expect("it listens");
        assert_eq!(told.recv().await, Some(FromPage::Sound("aGk=".to_owned())));

        for message in [
            ToPage::Ready,
            ToPage::Item { id: "a".to_owned() },
            ToPage::Sound(sound()),
            ToPage::Item { id: "b".to_owned() },
            ToPage::Sound(sound()),
            ToPage::Sound(sound()),
        ] {
            tells.send(message).await.expect("it plays");
        }

        for _ in 0..3 {
            assert!(plays.recv().await.expect("sound").contains("media"));
        }

        // The second one began half a second in...
        tokio::time::sleep(Duration::from_millis(700)).await;
        tells.send(ToPage::Hush).await.expect("it plays");
        assert_eq!(
            told.recv().await,
            Some(FromPage::Played {
                item: "b".to_owned(),
                ms: 200
            })
        );
        assert!(plays.recv().await.expect("a word").contains("clear"));

        // Its last words are heard before it hangs up...
        tells.send(ToPage::End { problem: None }).await.expect("it plays");
        assert!(plays.recv().await.expect("a mark").contains(LAST));
        assert!(!patched.is_finished());
        rings
            .send(FromPhone::Played(LAST.to_owned()))
            .await
            .expect("it listens");
        patched.await.expect("it ends");
        assert_eq!(told.recv().await, None);
    }
}
