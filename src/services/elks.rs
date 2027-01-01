//! What calls and text messages through 46elks share: its keys, its API, and the secret in the addresses it calls,
//! because it signs nothing. Text messages are here too, which this server asks for, so they need no public address.

use std::collections::HashSet;
use std::time::Duration;

use hmac::{Hmac, KeyInit, Mac};
use laravel::http::client::reqwest::Url;
use laravel::http::client::{self, PendingRequest, Response};
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::Sha256;
use subtle::ConstantTimeEq;

use crate::services::chat_apps::{Incoming, Me, Refusal, hex};
use crate::services::twilio::is_number;

const ADDRESS: &str = "https://api.46elks.com/a1/";
const TIMEOUT: Duration = Duration::from_secs(20);

/// How much a page holds, and how many pages to look through.
const PAGE: &str = "100";
const MOST_PAGES: usize = 10;

/// What it takes to use a number.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Keys {
    pub username: String,
    pub password: String,
    /// The number, with a plus and its country.
    pub number: String,
    /// When it was set up, in seconds. What came before isn't for us.
    pub since: i64,
}

impl Keys {
    /// What's wrong with them, if that shows without asking.
    pub fn problem(&self) -> Option<&'static str> {
        let is_username = self.username.starts_with('u') && is_id(&self.username);
        let is_password =
            (16..=100).contains(&self.password.len()) && self.password.bytes().all(|byte| byte.is_ascii_alphanumeric());

        if !is_username || !is_password {
            Some("Those don’t look like an API username, which starts with u, and its password. Copy both again.")
        } else if !is_number(&self.number) {
            Some("Write the number with a plus and its country, such as +46701234567.")
        } else {
            None
        }
    }

    /// What 46elks has to know to be let in. It follows from the password, so there's nothing more to keep.
    pub fn secret(&self) -> String {
        let mut mac = Hmac::<Sha256>::new_from_slice(self.password.as_bytes()).expect("a key of any length works");
        mac.update(b"nanocrew calls");

        hex(&mac.finalize().into_bytes())
    }

    pub fn knows(&self, secret: &str) -> bool {
        self.secret().as_bytes().ct_eq(secret.as_bytes()).into()
    }
}

/// It becomes part of an address, so only what looks like one will do.
pub(super) fn is_id(id: &str) -> bool {
    (20..=60).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_alphanumeric())
}

pub(super) fn can(entry: &Value, what: &str) -> bool {
    entry["capabilities"]
        .as_array()
        .is_some_and(|capabilities| capabilities.iter().any(|one| one == what))
}

pub struct Api {
    pub(super) keys: Keys,
}

impl Api {
    pub const fn new(keys: Keys) -> Self {
        Self { keys }
    }

    /// All numbers in the account that are in use.
    pub(super) async fn numbers(&self) -> Result<Vec<Value>, Refusal> {
        let mut all = Vec::new();
        let mut start: Option<String> = None;

        for _ in 0..MOST_PAGES {
            let mut inputs = vec![("limit", PAGE)];
            inputs.extend(start.as_deref().map(|start| ("start", start)));
            let mut found = self.get("numbers", &inputs).await?;

            if let Value::Array(numbers) = found["data"].take() {
                all.extend(numbers.into_iter().filter(|number| number["active"] != "no"));
            }

            start = found["next"].as_str().map(ToOwned::to_owned);

            if start.is_none() {
                break;
            }
        }

        Ok(all)
    }

    /// Which number it is, if it's in the account and can do this.
    pub async fn me(&self) -> Result<Result<Me, &'static str>, Refusal> {
        let numbers = self.numbers().await?;
        let Some(entry) = numbers
            .iter()
            .find(|number| number["number"] == self.keys.number.as_str())
        else {
            return Ok(Err(NOT_THERE));
        };

        if !can(entry, "sms") {
            return Ok(Err(
                "That number can’t send text messages. Get one at 46elks that has SMS.",
            ));
        }

        Ok(Ok(Me {
            workspace: self.keys.username.clone(),
            workspace_name: self.keys.number.clone(),
            app: self.keys.number.clone(),
            bot: self.keys.number.clone(),
        }))
    }

    pub async fn say(&self, chat: &str, text: &str) -> Result<(), Refusal> {
        self.post("sms", &[("from", &self.keys.number), ("to", chat), ("message", text)])
            .await
            .map(drop)
    }

    /// What came in for this number since then, oldest first, except what's known by its id already.
    pub async fn since(&self, earliest: Timestamp, known: &HashSet<String>) -> Result<Vec<Incoming>, Refusal> {
        let mut start: Option<String> = None;
        let mut new = Vec::new();

        for _ in 0..MOST_PAGES {
            let mut inputs = vec![("to", self.keys.number.as_str()), ("limit", PAGE)];
            inputs.extend(start.as_deref().map(|start| ("start", start)));
            let found = self.get("sms", &inputs).await?;
            // They come newest first, so once there's an old one, no page after this has anything new...
            let mut is_last = false;

            for message in found["data"].as_array().into_iter().flatten() {
                let Some(message) = incoming(message, &self.keys.number) else {
                    continue;
                };
                let is_early = message
                    .moment
                    .parse()
                    .is_ok_and(|sent: i64| sent < earliest.as_second());

                if is_early || known.contains(&message.message) {
                    is_last = true;
                } else {
                    new.push(message);
                }
            }

            start = found["next"].as_str().map(ToOwned::to_owned);

            if is_last || start.is_none() {
                break;
            }
        }

        new.reverse();

        Ok(new)
    }

    pub(super) async fn get(&self, path: &str, inputs: &[(&str, &str)]) -> Result<Value, Refusal> {
        let mut address = to(path)?;

        if !inputs.is_empty() {
            address.query_pairs_mut().extend_pairs(inputs);
        }

        self.send(client::get(address)).await
    }

    pub(super) async fn post(&self, path: &str, fields: &[(&str, &str)]) -> Result<Value, Refusal> {
        self.send(client::post(to(path)?).form(fields)).await
    }

    async fn send(&self, request: PendingRequest) -> Result<Value, Refusal> {
        let sent = request
            .basic_auth(&self.keys.username, &self.keys.password)
            .timeout(TIMEOUT)
            .send()
            .await;

        read(sent)
    }
}

pub(super) const NOT_THERE: &str = "That number isn’t in this 46elks account.";

fn to(path: &str) -> Result<Url, Refusal> {
    Url::parse(&format!("{ADDRESS}{path}")).map_err(|_| Refusal::Down)
}

fn read(response: Result<Response, client::Error>) -> Result<Value, Refusal> {
    let response = response.map_err(|_| Refusal::Down)?;

    if response.successful() {
        return response.json::<Value>().map_err(|_| Refusal::Down);
    }

    let status = response.status().as_u16();
    // It explains itself in a sentence, which only says what to look for...
    let why = response.text().to_lowercase();

    Err(match status {
        401 => Refusal::BadToken,
        402 | 403 if why.contains("credit") || why.contains("balance") => {
            Refusal::Rejected("the account has no money left".to_owned())
        }
        403 if why.contains("to number") => Refusal::Rejected("that number doesn’t exist".to_owned()),
        403 => Refusal::NotAllowed,
        429 => Refusal::TooFast { seconds: 10 },
        500.. => Refusal::Down,
        _ => Refusal::Rejected(format!("error {status}")),
    })
}

/// Read a message that someone sent to us.
fn incoming(message: &Value, number: &str) -> Option<Incoming> {
    let from = message["from"].as_str().filter(|from| is_number(from))?;

    if message["direction"] != "incoming" || message["to"] != number {
        return None;
    }

    Some(Incoming {
        sender: from.to_owned(),
        chat: from.to_owned(),
        message: message["id"].as_str()?.to_owned(),
        words: message["message"].as_str().unwrap_or_default().to_owned(),
        forwarded: false,
        among_others: false,
        pressed: None,
        files: Vec::new(),
        moment: moment(message["created"].as_str()?)?.as_second().to_string(),
        name: Some(from.to_owned()),
    })
}

/// Read a date such as `2017-03-14T08:44:34.135000`, which is in UTC without saying so.
fn moment(date: &str) -> Option<Timestamp> {
    format!("{}Z", date.trim_end_matches('Z')).parse().ok()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn keys() -> Keys {
        Keys {
            username: format!("u{}", "0".repeat(32)),
            password: "A".repeat(32),
            number: "+46701234567".to_owned(),
            since: 0,
        }
    }

    #[test]
    fn only_whoever_knows_the_secret_is_let_in() {
        let other = Keys {
            password: "B".repeat(32),
            ..keys()
        };

        assert!(keys().knows(&keys().secret()));
        assert!(!keys().knows(&other.secret()));
        assert!(!keys().knows(""));
        assert!(!keys().secret().contains("AAAA"));
    }

    #[test]
    fn a_message_is_read() {
        let message = |direction: &str, from: &str| {
            json!({
                "id": "s1", "direction": direction, "from": from, "to": "+46701234567", "message": "Hej",
                "created": "2024-01-15T20:16:07.503000",
            })
        };
        let read = incoming(&message("incoming", "+46709999999"), "+46701234567").expect("a message");
        assert_eq!((read.words.as_str(), read.moment.as_str()), ("Hej", "1705349767"));

        assert_eq!(incoming(&message("outgoing", "+46709999999"), "+46701234567"), None);
        // Nobody can answer a name...
        assert_eq!(incoming(&message("incoming", "Bank"), "+46701234567"), None);
        assert_eq!(incoming(&message("incoming", "+46709999999"), "+46700000000"), None);
    }
}
