//! Phone calls through Twilio. The server asks how a call is going, as it does for text messages, and Twilio
//! only opens the line that the sound goes over.

pub mod incoming;
pub mod line;
pub mod live;
pub mod numbers;
pub mod talk;

use laravel::http::client;
use laravel::http::client::reqwest::Url;
use serde_json::Value;

use crate::services::chat_apps::Refusal;
use crate::services::twilio::Api;

/// How long it rings before nobody seems to be there.
const RING_SECONDS: u32 = 45;

/// How a call is going, as Twilio sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Ringing,
    Answered,
    /// It's over, though it went through.
    Over,
    Busy,
    NoAnswer,
    /// Whoever set it up took it back before anyone answered.
    Canceled,
    Failed,
}

/// A call to make.
pub struct Outgoing<'a> {
    pub to: &'a str,
    /// Where Twilio opens the line, starting with `wss://`.
    pub line: &'a Url,
    /// What that line shows first, so that nobody else can take the call.
    pub call: &'a str,
    pub token: &'a str,
    /// Twilio hangs up after this, even if this server is gone.
    pub most_seconds: u32,
}

impl Api {
    /// Whether its number is in the account and can call people. If not, why.
    pub async fn can_call(&self) -> Result<Result<(), &'static str>, Refusal> {
        let found = self
            .get("IncomingPhoneNumbers.json", &[("PhoneNumber", self.number())])
            .await?;
        let number = found["incoming_phone_numbers"]
            .as_array()
            .and_then(|numbers| numbers.iter().find(|number| number["phone_number"] == self.number()));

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
        let answer = super::twilio::read(sent)?;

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

        match super::twilio::read(sent) {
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
    sid.strip_prefix("CA")
        .is_some_and(|rest| rest.len() == 32 && rest.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

/// It becomes part of an address that gets the token, so only a real one will do.
fn place(sid: &str) -> Result<String, Refusal> {
    is_call(sid)
        .then(|| format!("Calls/{sid}.json"))
        .ok_or_else(|| Refusal::Rejected("no such call".to_owned()))
}

fn state(call: &Value) -> Option<State> {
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

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_line_cannot_be_written_into() {
        let line = Url::parse("wss://nanocrew.test/calls/line").expect("an address");
        let words = open_line(&Outgoing {
            to: "+15550100",
            line: &line,
            call: r#"7"/><Hangup/>"#,
            token: "a&b",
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
}
