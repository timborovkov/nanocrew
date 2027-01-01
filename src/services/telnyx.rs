//! What calls and text messages through Telnyx share: its keys, its API and how it signs what it sends. Text
//! messages are here too. Telnyx keeps no list of what came in, so it has to call this server about each one.

use std::time::Duration;

use aws_lc_rs::signature::{ED25519, UnparsedPublicKey};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use laravel::http::client::reqwest::Url;
use laravel::http::client::{self, PendingRequest, Response};
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::services::chat_apps::{Attached, Incoming, Me, Refusal};
use crate::services::twilio::{THEIRS, is_number};

const ADDRESS: &str = "https://api.telnyx.com/v2/";
const TIMEOUT: Duration = Duration::from_secs(20);
/// How old something signed may be, in seconds.
const FRESH_FOR: i64 = 300;

/// What it takes to use a number.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Keys {
    pub api_key: String,
    /// What Telnyx signs with has this other half. It isn't secret.
    pub public_key: String,
    /// The number, with a plus and its country.
    pub number: String,
}

impl Keys {
    /// What's wrong with them, if that shows without asking.
    pub fn problem(&self) -> Option<&'static str> {
        let is_key =
            (16..=200).contains(&self.api_key.len()) && self.api_key.bytes().all(|byte| byte.is_ascii_graphic());
        let is_public = BASE64_STANDARD
            .decode(&self.public_key)
            .is_ok_and(|bytes| bytes.len() == 32);

        if !is_key {
            Some("That doesn’t look like an API key, which starts with KEY. Copy it again.")
        } else if !is_public {
            Some("That isn’t the public key. It’s beside the API keys at Telnyx, and ends with =.")
        } else if !is_number(&self.number) {
            Some("Write the number with a plus and its country, such as +4915112345678.")
        } else {
            None
        }
    }

    /// Whether Telnyx sent exactly this, just now.
    pub fn signed(&self, body: &[u8], timestamp: &str, signature: &str) -> bool {
        let is_fresh = timestamp
            .parse::<i64>()
            .is_ok_and(|at| (laravel::now().timestamp().as_second() - at).abs() <= FRESH_FOR);
        let (Ok(key), Ok(signature)) = (
            BASE64_STANDARD.decode(&self.public_key),
            BASE64_STANDARD.decode(signature),
        ) else {
            return false;
        };
        let signed = [timestamp.as_bytes(), b"|", body].concat();

        is_fresh
            && UnparsedPublicKey::new(&ED25519, key)
                .verify(&signed, &signature)
                .is_ok()
    }
}

pub struct Api {
    pub(super) keys: Keys,
}

impl Api {
    pub const fn new(keys: Keys) -> Self {
        Self { keys }
    }

    /// What Telnyx knows of this number, if it's in the account.
    pub async fn entry(&self) -> Result<Option<Value>, Refusal> {
        // It finds nothing with a plus...
        let digits = self.keys.number.trim_start_matches('+');
        let found = self.get("phone_numbers", &[("filter[phone_number]", digits)]).await?;

        Ok(found["data"].as_array().and_then(|numbers| {
            numbers
                .iter()
                .find(|number| number["phone_number"] == self.keys.number.as_str())
                .cloned()
        }))
    }

    /// What's set up for text messages to a number, by its entry.
    pub(super) async fn messaging(&self, entry: &Value) -> Result<Value, Refusal> {
        let mut settings = self
            .get(&format!("phone_numbers/{}/messaging", id(entry)?), &[])
            .await?;

        Ok(settings["data"].take())
    }

    /// Which number it is, if it's in the account and can do this.
    pub async fn me(&self) -> Result<Result<Me, &'static str>, Refusal> {
        let Some(entry) = self.entry().await? else {
            return Ok(Err(NOT_THERE));
        };
        let settings = self.messaging(&entry).await?;

        Ok(Ok(Me {
            workspace: settings["organization_id"]
                .as_str()
                .unwrap_or(&self.keys.number)
                .to_owned(),
            workspace_name: self.keys.number.clone(),
            app: self.keys.number.clone(),
            bot: self.keys.number.clone(),
        }))
    }

    /// Have Telnyx call this address about each message to the number, and return the messaging profile that does it.
    /// If it can't, why.
    pub async fn hear_at(&self, address: &str) -> Result<Result<String, &'static str>, Refusal> {
        let Some(entry) = self.entry().await? else {
            return Ok(Err(NOT_THERE));
        };
        let settings = self.messaging(&entry).await?;

        if settings["features"].is_object() && settings["features"]["sms"].is_null() {
            return Ok(Err(
                "That number can’t send text messages. Get one at Telnyx that has SMS.",
            ));
        }

        let news = json!({ "webhook_url": address, "webhook_api_version": "2" });

        let Some(profile) = settings["messaging_profile_id"].as_str().filter(|id| is_id(id)) else {
            let made = self
                .send(client::post(self.to("messaging_profiles", &[])?).json(json!({
                    "name": "Nanocrew",
                    "whitelisted_destinations": ["*"],
                    "webhook_url": address,
                    "webhook_api_version": "2",
                })))
                .await?;

            let profile = id(&made["data"])?;

            self.send(
                client::patch(self.to(&format!("phone_numbers/{}/messaging", id(&entry)?), &[])?)
                    .json(json!({ "messaging_profile_id": profile })),
            )
            .await?;

            return Ok(Ok(profile.to_owned()));
        };
        let place = format!("messaging_profiles/{profile}");
        let now = self.get(&place, &[]).await?;

        // Other numbers can share it...
        if let Some(other) = now["data"]["webhook_url"].as_str()
            && !other.is_empty()
            && other != address
        {
            return Ok(Err(
                "This number’s messaging profile at Telnyx sends its messages somewhere else. Give the number a profile of its own there.",
            ));
        }

        self.send(client::patch(self.to(&place, &[])?).json(news)).await?;

        Ok(Ok(profile.to_owned()))
    }

    /// Don't have it call this address any more. Whatever else someone set up there stays, and so does the profile
    /// that another number of ours needs now.
    pub async fn stop_hearing_at(&self, address: &str, needed: Option<&str>) -> Result<(), Refusal> {
        let Some(entry) = self.entry().await? else {
            return Ok(());
        };
        let settings = self.messaging(&entry).await?;
        let Some(profile) = settings["messaging_profile_id"]
            .as_str()
            .filter(|id| is_id(id) && Some(*id) != needed)
        else {
            return Ok(());
        };
        let place = format!("messaging_profiles/{profile}");
        let now = self.get(&place, &[]).await?;

        if now["data"]["webhook_url"] != address {
            return Ok(());
        }

        self.send(client::patch(self.to(&place, &[])?).json(json!({ "webhook_url": "" })))
            .await
            .map(drop)
    }

    pub async fn say(&self, chat: &str, text: &str) -> Result<(), Refusal> {
        self.send(client::post(self.to("messages", &[])?).json(json!({
            "from": self.keys.number,
            "to": chat,
            "text": text,
        })))
        .await
        .map(drop)
    }

    pub(super) async fn get(&self, path: &str, inputs: &[(&str, &str)]) -> Result<Value, Refusal> {
        self.send(client::get(self.to(path, inputs)?)).await
    }

    pub(super) fn to(&self, path: &str, inputs: &[(&str, &str)]) -> Result<Url, Refusal> {
        let mut address = Url::parse(&format!("{ADDRESS}{path}")).map_err(|_| Refusal::Down)?;

        if !inputs.is_empty() {
            address.query_pairs_mut().extend_pairs(inputs);
        }

        Ok(address)
    }

    pub(super) async fn send(&self, request: PendingRequest) -> Result<Value, Refusal> {
        read(request.token(&self.keys.api_key).timeout(TIMEOUT).send().await)
    }
}

const NOT_THERE: &str = "That number isn’t in this Telnyx account.";

/// It becomes part of an address, so only what looks like one will do.
pub(super) fn is_id(id: &str) -> bool {
    (1..=100).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

pub(super) fn id(entry: &Value) -> Result<&str, Refusal> {
    entry["id"].as_str().filter(|id| is_id(id)).ok_or(Refusal::Down)
}

fn read(response: Result<Response, client::Error>) -> Result<Value, Refusal> {
    let response = response.map_err(|_| Refusal::Down)?;
    let wait = response.header("retry-after").and_then(|after| after.parse().ok());
    let answer = response.json::<Value>();

    if response.successful() {
        return answer.map_err(|_| Refusal::Down);
    }

    let status = response.status().as_u16();
    let code = answer
        .ok()
        .and_then(|answer| match &answer["errors"][0]["code"] {
            Value::String(code) => Some(code.chars().filter(char::is_ascii_alphanumeric).take(12).collect()),
            Value::Number(code) => Some(code.to_string()),
            _ => None,
        })
        .unwrap_or_else(|| status.to_string());

    Err(match status {
        401 => Refusal::BadToken,
        429 => Refusal::TooFast {
            seconds: wait.unwrap_or(10),
        },
        // They texted STOP, which is no trouble with the account...
        403 if code != "40300" => Refusal::NotAllowed,
        500.. => Refusal::Down,
        _ => Refusal::Rejected(format!("error {code}")),
    })
}

/// Read a message that someone sent to us, from what Telnyx calls us with.
pub fn incoming(event: &Value, number: &str) -> Option<Incoming> {
    let event = &event["data"];
    let message = &event["payload"];
    let from = message["from"]["phone_number"]
        .as_str()
        .filter(|from| is_number(from))?;
    let is_for_us = message["to"].as_array()?.iter().any(|to| to["phone_number"] == number);
    let words = message["text"].as_str().unwrap_or_default();

    if event["event_type"] != "message.received" || !is_for_us || THEIRS.contains(&words.trim().to_lowercase().as_str())
    {
        return None;
    }

    let at: Timestamp = message["received_at"]
        .as_str()
        .or_else(|| event["occurred_at"].as_str())?
        .parse()
        .ok()?;
    let has_pictures = message["media"].as_array().is_some_and(|media| !media.is_empty());

    Some(Incoming {
        sender: from.to_owned(),
        chat: from.to_owned(),
        message: message["id"].as_str()?.to_owned(),
        words: words.to_owned(),
        forwarded: false,
        among_others: false,
        pressed: None,
        // They aren't read, so whoever sent one hears that...
        files: has_pictures
            .then(|| Attached {
                name: "picture".to_owned(),
                address: None,
                size: None,
            })
            .into_iter()
            .collect(),
        moment: at.as_second().to_string(),
        name: Some(from.to_owned()),
    })
}

#[cfg(test)]
mod tests {
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
    use laravel::testing::prelude::*;

    use super::*;

    #[laravel::test(app = crate::testing::create)]
    async fn only_telnyx_signs_like_telnyx(_app: Application) {
        let pair = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).expect("a key");
        let keys = Keys {
            api_key: "KEY0123456789abcdef".to_owned(),
            public_key: BASE64_STANDARD.encode(pair.public_key().as_ref()),
            number: "+15550783881".to_owned(),
        };
        assert_eq!(keys.problem(), None);

        let now = laravel::now().timestamp().as_second();
        let sign = |at: i64, body: &str| BASE64_STANDARD.encode(pair.sign(format!("{at}|{body}").as_bytes()).as_ref());

        assert!(keys.signed(b"{}", &now.to_string(), &sign(now, "{}")));
        assert!(!keys.signed(b"{ }", &now.to_string(), &sign(now, "{}")));
        assert!(!keys.signed(b"{}", &now.to_string(), ""));
        assert!(!keys.signed(b"{}", "", &sign(now, "{}")));

        // Nobody can send it again later...
        let before = now - FRESH_FOR - 1;
        assert!(!keys.signed(b"{}", &before.to_string(), &sign(before, "{}")));
    }

    #[laravel::test(app = crate::testing::create)]
    async fn someone_who_texted_stop_is_no_trouble_with_the_account(_app: Application) {
        let _http = client::fake()
            .with("api.telnyx.com/*", |request: &client::Request| {
                let opted_out = request.json::<Value>().is_ok_and(|body| body["to"] == "+13125550001");
                let code = if opted_out { "40300" } else { "40305" };

                client::response()
                    .status(403)
                    .json(json!({ "errors": [{ "code": code }] }))
            })
            .prevent_stray_requests();
        let api = Api::new(Keys {
            api_key: "KEY0123456789abcdef".to_owned(),
            public_key: String::new(),
            number: "+15550783881".to_owned(),
        });

        assert_eq!(
            api.say("+13125550001", "Hi").await,
            Err(Refusal::Rejected("error 40300".to_owned()))
        );
        assert_eq!(api.say("+13125550002", "Hi").await, Err(Refusal::NotAllowed));
    }

    #[test]
    fn a_message_is_read() {
        let event = |kind: &str, text: &str| {
            json!({ "data": { "event_type": kind, "payload": {
                "id": "84cca175", "from": { "phone_number": "+13125550001" }, "to": [{ "phone_number": "+15550783881" }],
                "text": text, "received_at": "2024-01-15T20:16:07.503+00:00", "media": [],
            } } })
        };
        let read = incoming(&event("message.received", "Hello"), "+15550783881").expect("a message");
        assert_eq!((read.sender.as_str(), read.words.as_str()), ("+13125550001", "Hello"));
        assert_eq!(read.moment, "1705349767");

        assert_eq!(incoming(&event("message.sent", "Hello"), "+15550783881"), None);
        assert_eq!(incoming(&event("message.received", "Hello"), "+15550000000"), None);
        // Telnyx answers that itself...
        assert_eq!(incoming(&event("message.received", " HELP"), "+15550783881"), None);
    }
}
