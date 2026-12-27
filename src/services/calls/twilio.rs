//! Calls through Twilio. It asks this server what to do with one in its own XML, and signs that.

use std::collections::BTreeMap;
use std::fmt::Write;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use hmac::{Hmac, KeyInit, Mac};
use laravel::http::client;
use laravel::http::client::reqwest::Url;
use serde_json::Value;
use sha1::Sha1;

use super::incoming::{Answer, CODE_DIGITS, TO_NANO, TYPES_WITHIN};
use super::{Outgoing, RING_SECONDS, State, escaped};
use crate::services::chat_apps::Refusal;
use crate::services::twilio::Api;

impl Api {
    /// Whether its number is in the account and can call people. If not, why.
    pub async fn can_call(&self) -> Result<Result<(), &'static str>, Refusal> {
        let number = self.entry().await?;

        Ok(match number {
            None => Err("That number isn’t in this Twilio account."),
            Some(number) if number["capabilities"]["voice"] == false => {
                Err("That number can’t make calls. Get one at Twilio that has Voice.")
            }
            Some(_) => Ok(()),
        })
    }

    /// Ring someone up, and return Twilio's name for the call.
    pub async fn ring(&self, call: &Outgoing<'_>) -> Result<String, Refusal> {
        let sent = self
            .ask(client::post(self.to("Calls.json", &[])?))
            .form([
                ("From", self.number()),
                ("To", call.to),
                ("Twiml", &open_line(call)),
                ("Timeout", &RING_SECONDS.to_string()),
                ("TimeLimit", &call.most_seconds.to_string()),
            ])
            .send()
            .await;
        let answer = crate::services::twilio::read(sent)?;

        answer["sid"]
            .as_str()
            .filter(|sid| is_call(sid))
            .map(ToOwned::to_owned)
            .ok_or(Refusal::Down)
    }

    /// How it's going. Returns nothing for a word of Twilio's that isn't known.
    pub async fn state(&self, sid: &str) -> Result<Option<State>, Refusal> {
        let call = self.get(&place(sid)?, &[]).await?;

        Ok(state(&call))
    }

    /// End a call. It's fine if it's over already.
    pub async fn hang_up(&self, sid: &str) -> Result<(), Refusal> {
        let sent = self
            .ask(client::post(self.to(&place(sid)?, &[])?))
            .form([("Status", "completed")])
            .send()
            .await;

        match crate::services::twilio::read(sent) {
            // It says the same for one that's over and one that it can't end...
            Err(Refusal::Rejected(why)) => match self.state(sid).await? {
                Some(State::Ringing | State::Answered) | None => Err(Refusal::Rejected(why)),
                Some(_) => Ok(()),
            },
            ended => ended.map(drop),
        }
    }
}

fn is_call(sid: &str) -> bool {
    crate::services::twilio::is_sid(sid, "CA")
}

/// It becomes part of an address that gets the token, so only a real one will do.
fn place(sid: &str) -> Result<String, Refusal> {
    is_call(sid)
        .then(|| format!("Calls/{sid}.json"))
        .ok_or_else(|| Refusal::Rejected("no such call".to_owned()))
}

pub(super) fn state(call: &Value) -> Option<State> {
    Some(match call["status"].as_str()? {
        "queued" | "initiated" | "ringing" => State::Ringing,
        "in-progress" => State::Answered,
        "completed" => State::Over,
        "busy" => State::Busy,
        "no-answer" => State::NoAnswer,
        "canceled" => State::Canceled,
        "failed" => State::Failed,
        _ => return None,
    })
}

/// What Twilio does once someone answers.
fn open_line(call: &Outgoing<'_>) -> String {
    format!(
        "<Response><Connect>{}</Connect></Response>",
        stream(call.line, call.call, call.token)
    )
}

/// The line, and what it shows first.
fn stream(line: &Url, call: &str, token: &str) -> String {
    format!(
        r#"<Stream url="{}"><Parameter name="call" value="{}"/><Parameter name="token" value="{}"/></Stream>"#,
        escaped(line.as_str()),
        escaped(call),
        escaped(token),
    )
}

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
    crate::services::twilio::is_sid(sid, "PN")
}

/// What Twilio does with a call next.
pub(super) fn twiml(answer: &Answer<'_>) -> String {
    let mut twiml = r#"<?xml version="1.0" encoding="UTF-8"?><Response>"#.to_owned();
    // It's written into memory, which doesn't fail...
    let _ = match answer {
        Answer::Say(said) => write!(twiml, "<Say>{}</Say><Hangup/>", escaped(said.words())),
        Answer::AskCode { say, then } => write!(
            twiml,
            r#"<Gather input="dtmf" numDigits="{CODE_DIGITS}" timeout="{TYPES_WITHIN}" actionOnEmptyResult="true" method="POST" action="{}"><Say>{}</Say></Gather>"#,
            escaped(then),
            escaped(say.words()),
        ),
        Answer::Connect { line, token } => {
            write!(twiml, "<Connect>{}</Connect><Hangup/>", stream(line, TO_NANO, token))
        }
    };
    twiml.push_str("</Response>");

    twiml
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::services::calls::incoming::Said;
    use crate::services::twilio::Keys;

    #[test]
    fn a_line_cannot_be_written_into() {
        let line = Url::parse("wss://nanocrew.test/calls/line").expect("an address");
        let words = open_line(&Outgoing {
            to: "+15550100",
            line: &line,
            call: r#"7"/><Hangup/>"#,
            token: "a&b",
            answered: "",
            most_seconds: 60,
        });

        assert!(words.contains(r#"url="wss://nanocrew.test/calls/line""#));
        assert!(words.contains(r#"value="7&quot;/&gt;&lt;Hangup/&gt;""#));
        assert!(words.contains(r#"value="a&amp;b""#));
    }

    #[test]
    fn only_a_real_call_becomes_an_address() {
        let sid = format!("CA{}", "0a".repeat(16));

        assert_eq!(place(&sid).ok(), Some(format!("Calls/{sid}.json")));

        for other in ["", "CA12", "../Messages", &format!("CA{}/", "0a".repeat(16))] {
            assert!(place(other).is_err(), "{other}");
        }
    }

    #[test]
    fn states_are_read() {
        for (word, expected) in [
            ("queued", Some(State::Ringing)),
            ("in-progress", Some(State::Answered)),
            ("no-answer", Some(State::NoAnswer)),
            ("completed", Some(State::Over)),
            ("something-new", None),
        ] {
            assert_eq!(state(&json!({ "status": word })), expected, "{word}");
        }
    }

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
        let twiml = twiml(&Answer::Say(Said::Other("</Say><Dial>1</Dial>".to_owned())));
        assert!(twiml.contains("<Say>&lt;/Say&gt;&lt;Dial&gt;1&lt;/Dial&gt;</Say><Hangup/>"));

        let ask = super::twiml(&Answer::AskCode {
            say: Said::AskCode,
            then: "https://crew.test/api?a=1&b=2",
        });
        assert!(ask.contains(r#"action="https://crew.test/api?a=1&amp;b=2""#));
    }
}
