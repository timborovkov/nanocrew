//! Calls through 46elks. It takes JSON instead of XML, plays recordings because it has no voice of its own, and opens
//! a line only by calling a second number, a free one that's made for that.

use serde_json::{Value, json};

use super::incoming::{Answer, CODE_DIGITS, Said, TYPES_WITHIN};
use super::{Ours, Outgoing, Prepared, RING_SECONDS, State};
use crate::services::chat_apps::Refusal;
use crate::services::elks::{Api, NOT_THERE, can, is_id};

/// An account at 46elks, with the number that opens a line.
pub struct Line {
    pub api: Api,
    pub socket: String,
    /// Where our recordings are.
    pub clips: String,
}

impl Line {
    /// Find or get the number that opens a line, and have it open ours.
    pub(super) async fn prepare(&self, ours: &Ours<'_>) -> Result<Result<Prepared, &'static str>, Refusal> {
        let numbers = self.api.numbers().await?;
        let Some(entry) = numbers
            .iter()
            .find(|number| number["number"] == self.api.keys.number.as_str())
        else {
            return Ok(Err(NOT_THERE));
        };

        if !can(entry, "voice") {
            return Ok(Err("That number can’t make calls. Get one at 46elks that has Voice."));
        }

        let line = self.keyed(ours.line.as_str());
        let sockets = || numbers.iter().filter(|number| can(number, "websocket"));
        let opens = |number: &&Value| {
            number["websocket_url"]
                .as_str()
                .and_then(|address| address.split('?').next())
                == Some(ours.line.as_str())
        };
        let is_free = |number: &&Value| number["websocket_url"].as_str().is_none_or(str::is_empty);
        let socket = match sockets().find(opens).or_else(|| sockets().find(is_free)) {
            Some(found) => {
                if found["websocket_url"] != line.as_str() {
                    self.api
                        .post(&place("numbers", found)?, &[("websocket_url", &line)])
                        .await?;
                }

                found.clone()
            }
            None => {
                let made = self
                    .api
                    .post("numbers", &[("country", "se"), ("capabilities", "websocket")])
                    .await?;
                self.api
                    .post(
                        &place("numbers", &made)?,
                        &[("websocket_url", &line), ("name", "Nanocrew")],
                    )
                    .await?;

                made
            }
        };

        Ok(Ok(Prepared {
            account: self.api.keys.username.clone(),
            application: Some(socket["number"].as_str().ok_or(Refusal::Down)?.to_owned()),
        }))
    }

    pub(super) async fn ring(&self, call: &Outgoing<'_>) -> Result<String, Refusal> {
        let answer = self
            .api
            .post(
                "calls",
                &[
                    ("from", &self.api.keys.number),
                    ("to", call.to),
                    ("voice_start", &self.keyed(call.answered)),
                    ("timeout", &RING_SECONDS.to_string()),
                ],
            )
            .await?;

        answer["id"]
            .as_str()
            .filter(|id| is_id(id))
            .map(ToOwned::to_owned)
            .ok_or(Refusal::Down)
    }

    pub(super) async fn state(&self, sid: &str) -> Result<Option<State>, Refusal> {
        let call = self.api.get(&place("calls", &json!({ "id": sid }))?, &[]).await?;

        Ok(state(&call))
    }

    pub(super) async fn answer_at(&self, address: &str) -> Result<(), Refusal> {
        self.send_calls_to(&self.keyed(address), |_| true).await
    }

    pub(super) async fn stop_answering_at(&self, address: &str) -> Result<(), Refusal> {
        let ours = self.keyed(address);

        self.send_calls_to("none", |entry| entry["voice_start"] == ours.as_str())
            .await
    }

    async fn send_calls_to(&self, address: &str, only_if: impl Fn(&Value) -> bool) -> Result<(), Refusal> {
        let numbers = self.api.numbers().await?;
        let entry = numbers
            .iter()
            .find(|number| number["number"] == self.api.keys.number.as_str())
            .ok_or_else(|| Refusal::Rejected("the number isn’t in this account".to_owned()))?;

        if !only_if(entry) {
            return Ok(());
        }

        self.api
            .post(&place("numbers", entry)?, &[("voice_start", address)])
            .await
            .map(drop)
    }

    /// An address of ours with what lets 46elks in.
    fn keyed(&self, address: &str) -> String {
        let and = if address.contains('?') { '&' } else { '?' };

        format!("{address}{and}key={}", self.api.keys.secret())
    }

    /// What 46elks does with a call next.
    pub(super) fn actions(&self, answer: &Answer<'_>) -> Value {
        let clip = |said: &Said| format!("{}/{}", self.clips, said.clip());

        match answer {
            Answer::Say(said) => json!({ "play": clip(said), "skippable": false }),
            Answer::AskCode { say, then } => json!({
                "ivr": clip(say),
                "digits": CODE_DIGITS,
                "timeout": TYPES_WITHIN,
                "repeat": 1,
                "next": self.keyed(then),
            }),
            Answer::Connect { .. } => self.open(),
        }
    }

    /// Open the line for a call that someone answered.
    pub fn open(&self) -> Value {
        json!({ "connect": self.socket })
    }

    /// Whether this line may be one that 46elks opened.
    pub fn knows(&self, secret: &str) -> bool {
        self.api.keys.knows(secret)
    }
}

/// Where something is, by its ID. That becomes part of an address, so only what looks like one will do.
fn place(what: &str, entry: &Value) -> Result<String, Refusal> {
    entry["id"]
        .as_str()
        .filter(|id| is_id(id))
        .map(|id| format!("{what}/{id}"))
        .ok_or_else(|| Refusal::Rejected("no such entry".to_owned()))
}

fn state(call: &Value) -> Option<State> {
    Some(match call["state"].as_str()? {
        // It has this from when someone picked up...
        "ongoing" if call["start"].as_str().is_some_and(|start| !start.is_empty()) => State::Answered,
        "ongoing" => State::Ringing,
        "success" => State::Over,
        "busy" => State::Busy,
        "failed" => State::Unreached,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::elks::Keys;

    #[test]
    fn answers_are_put_as_actions() {
        let line = Line {
            api: Api::new(Keys {
                username: String::new(),
                password: "secret".to_owned(),
                number: "+46701234567".to_owned(),
                since: 0,
            }),
            socket: "+4600100".to_owned(),
            clips: "https://crew.test/phone".to_owned(),
        };
        let key = line.api.keys.secret();

        assert_eq!(
            line.actions(&Answer::Say(Said::Goodbye)),
            json!({ "play": "https://crew.test/phone/goodbye.mp3", "skippable": false })
        );
        assert_eq!(
            line.actions(&Answer::AskCode {
                say: Said::AskCode,
                then: "https://crew.test/api/calls/incoming/code?try=1",
            })["next"],
            format!("https://crew.test/api/calls/incoming/code?try=1&key={key}")
        );
        assert_eq!(line.open(), json!({ "connect": "+4600100" }));
    }

    #[test]
    fn states_are_read() {
        for (call, expected) in [
            (json!({ "state": "ongoing" }), Some(State::Ringing)),
            (
                json!({ "state": "ongoing", "start": "2018-02-20T11:55:41.528000" }),
                Some(State::Answered),
            ),
            (json!({ "state": "success" }), Some(State::Over)),
            (json!({ "state": "busy" }), Some(State::Busy)),
            (json!({ "state": "failed" }), Some(State::Unreached)),
            (json!({ "state": "something-new" }), None),
        ] {
            assert_eq!(state(&call), expected, "{call}");
        }
    }
}
