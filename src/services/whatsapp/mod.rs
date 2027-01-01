//! WhatsApp's side of a business number, through Meta's own API. Programs that act as someone's phone
//! aren't allowed there, and can cost them their account.

use std::time::Duration;

use hmac::{Hmac, KeyInit, Mac};
use laravel::http::client::reqwest::Url;
use laravel::http::client::{self, PendingRequest, Response};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::Sha256;

use crate::services::chat_apps::{Me, Refusal, Sending, hex, read_file};

pub mod incoming;

const ADDRESS: &str = "https://graph.facebook.com/v27.0";
const TIMEOUT: Duration = Duration::from_secs(20);
const FILE_TIMEOUT: Duration = Duration::from_secs(60);
const SEND_TIMEOUT: Duration = Duration::from_secs(120);

/// The pictures it surely shows. People get a link to any other.
const PICTURES: [&str; 2] = ["image/jpeg", "image/png"];

/// Where Meta keeps what people send. The token goes along, so it goes nowhere else.
const FILES: [&str; 2] = ["fbsbx.com", "fbcdn.net"];

/// How long someone can be written to after they wrote. After that Meta only takes templates it approved.
pub const WINDOW: laravel::time::SignedDuration = laravel::time::SignedDuration::from_hours(24);

/// What it takes to be a number.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Keys {
    /// The number's id at Meta, not the number.
    pub phone: String,
    /// The business account that the number is in.
    pub account: String,
    pub token: String,
    /// The app's secret. Meta signs what it sends with it.
    pub secret: String,
    /// What Meta has to say when it asks whether this server is the right one. We made it up.
    pub greeting: String,
}

pub struct Api {
    keys: Keys,
}

impl Keys {
    /// What doesn't look right, so nothing else ends up in an address or a header.
    pub fn problem(&self) -> Option<&'static str> {
        let is_id = |id: &str| (5..=30).contains(&id.len()) && id.bytes().all(|byte| byte.is_ascii_digit());
        let is_word =
            |word: &str, most| (16..=most).contains(&word.len()) && word.bytes().all(|byte| byte.is_ascii_graphic());

        if !is_id(&self.phone) || !is_id(&self.account) {
            Some("Both ids are only digits. Take the phone number’s id, not the number itself.")
        } else if !is_word(&self.token, 1_000) || !is_word(&self.secret, 100) {
            Some("That doesn’t look like an access token and an app secret. Copy both again.")
        } else {
            None
        }
    }

    /// Whether Meta signed this. `signature` is the header it came with.
    pub fn signed(&self, body: &[u8], signature: &str) -> bool {
        let (Some(signature), Ok(mut mac)) = (
            signature.strip_prefix("sha256=").and_then(unhex),
            Hmac::<Sha256>::new_from_slice(self.secret.as_bytes()),
        ) else {
            return false;
        };
        mac.update(body);

        mac.verify_slice(&signature).is_ok()
    }

    /// Shows Meta that whoever has the token also has the app's secret.
    fn proof(&self) -> String {
        let mut mac = Hmac::<Sha256>::new_from_slice(self.secret.as_bytes()).expect("a key of any length works");
        mac.update(self.token.as_bytes());

        hex(&mac.finalize().into_bytes())
    }
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    let digits: Option<Vec<u8>> = text
        .chars()
        .map(|char| char.to_digit(16).and_then(|digit| u8::try_from(digit).ok()))
        .collect();
    let digits = digits.filter(|digits| digits.len() % 2 == 0)?;

    Some(digits.chunks(2).map(|pair| pair[0] << 4 | pair[1]).collect())
}

impl Api {
    pub const fn new(keys: Keys) -> Self {
        Self { keys }
    }

    /// Which number it is. It also has Meta send this app what the business account gets.
    pub async fn me(&self) -> Result<Result<Me, &'static str>, Refusal> {
        let numbers = self
            .get(
                &format!("{}/phone_numbers", self.keys.account),
                "id,display_phone_number,verified_name",
            )
            .await?;
        let number = numbers["data"]
            .as_array()
            .and_then(|numbers| numbers.iter().find(|number| number["id"] == self.keys.phone.as_str()));

        let Some(number) = number else {
            return Ok(Err("That number isn’t in that business account. Copy both ids again."));
        };
        let read = |name: &str| number[name].as_str().unwrap_or_default().to_owned();
        let me = Me {
            workspace: self.keys.account.clone(),
            workspace_name: read("verified_name"),
            // Only its digits, as in a link...
            app: read("display_phone_number")
                .chars()
                .filter(char::is_ascii_digit)
                .collect(),
            bot: self.keys.phone.clone(),
        };

        self.post(&format!("{}/subscribed_apps", self.keys.account), &json!({}))
            .await?;

        Ok(Ok(me))
    }

    pub async fn say(&self, chat: &str, text: &str) -> Result<(), Refusal> {
        self.message(&json!({
            "messaging_product": "whatsapp",
            "recipient_type": "individual",
            recipient(chat): chat,
            "type": "text",
            // Meta would open whatever a nano links to...
            "text": { "preview_url": false, "body": text },
        }))
        .await
    }

    /// Send a file. Meta only takes some kinds: PDF, plain text, office files and pictures.
    /// Returns its id, because Meta only looks at some of them after it took them.
    pub async fn give(&self, chat: &str, file: &Sending) -> Result<Option<String>, Refusal> {
        if file.media_type.starts_with("image/") && !PICTURES.contains(&file.media_type.as_str()) {
            return Err(Refusal::Rejected("a kind of picture it doesn't show".to_owned()));
        }

        // It knows no other text than plain, which the rest also is, such as Markdown or CSV...
        let media_type = if file.media_type.starts_with("text/") {
            "text/plain"
        } else {
            &file.media_type
        };
        let address = self.to(&format!("{}/media", self.keys.phone), &[])?;
        let request = client::post(address).token(&self.keys.token).timeout(SEND_TIMEOUT);
        let kept = read(
            request
                .form([("messaging_product", "whatsapp"), ("type", media_type)])
                .attach("file", file.attached().mime(media_type))
                .await,
        )?;
        let mut body = json!({
            "messaging_product": "whatsapp",
            "recipient_type": "individual",
            recipient(chat): chat,
        });

        if PICTURES.contains(&media_type) {
            body["type"] = "image".into();
            body["image"] = json!({ "id": kept["id"] });
        } else {
            body["type"] = "document".into();
            body["document"] = json!({ "id": kept["id"], "filename": file.name });
        }

        let sent = self.post(&format!("{}/messages", self.keys.phone), &body).await?;

        Ok(sent["messages"][0]["id"].as_str().map(str::to_owned))
    }

    /// Two blue ticks, and a sign that someone writes.
    pub async fn mark_seen(&self, message: &str) -> Result<(), Refusal> {
        self.message(&json!({
            "messaging_product": "whatsapp",
            "status": "read",
            "message_id": message,
            "typing_indicator": { "type": "text" },
        }))
        .await
    }

    /// Read a file by its id, or nothing if it's larger than `most`.
    pub async fn download(&self, id: &str, most: usize) -> Result<Option<Vec<u8>>, Refusal> {
        if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(Refusal::Rejected("a file without an id".to_owned()));
        }

        let about = self.get(id, "url,file_size").await?;
        let size = &about["file_size"];
        let size = size.as_u64().or_else(|| size.as_str()?.parse().ok());

        if size.is_some_and(|size| size > most as u64) {
            return Ok(None);
        }

        let address = about["url"].as_str().unwrap_or_default();

        if !may_fetch(address) {
            return Err(Refusal::Rejected("a file somewhere else".to_owned()));
        }

        read_file(client::get(address).token(&self.keys.token).timeout(FILE_TIMEOUT), most).await
    }

    async fn message(&self, body: &Value) -> Result<(), Refusal> {
        self.post(&format!("{}/messages", self.keys.phone), body)
            .await
            .map(drop)
    }

    async fn post(&self, path: &str, body: &Value) -> Result<Value, Refusal> {
        let address = self.to(path, &[])?;

        read(self.ask(client::post(address)).json(body).await)
    }

    async fn get(&self, path: &str, fields: &str) -> Result<Value, Refusal> {
        let address = self.to(path, &[("fields", fields)])?;

        read(self.ask(client::get(address)).send().await)
    }

    fn to(&self, path: &str, inputs: &[(&str, &str)]) -> Result<Url, Refusal> {
        let mut address = Url::parse(&format!("{ADDRESS}/{path}")).map_err(|_| Refusal::Down)?;
        address
            .query_pairs_mut()
            .extend_pairs(inputs)
            .append_pair("appsecret_proof", &self.keys.proof());

        Ok(address)
    }

    fn ask(&self, request: PendingRequest) -> PendingRequest {
        request.token(&self.keys.token).timeout(TIMEOUT)
    }
}

/// How to say who gets it. People with a username may hide their number, and are written to by their id.
fn recipient(chat: &str) -> &'static str {
    if chat.bytes().all(|byte| byte.is_ascii_digit()) {
        "to"
    } else {
        "recipient"
    }
}

fn may_fetch(address: &str) -> bool {
    Url::parse(address).is_ok_and(|address| {
        address.scheme() == "https"
            && address.port().is_none()
            && address.host_str().is_some_and(|host| {
                FILES.iter().any(|place| {
                    host.strip_suffix(place)
                        .is_some_and(|before| before.is_empty() || before.ends_with('.'))
                })
            })
    })
}

fn read(response: Result<Response, client::Error>) -> Result<Value, Refusal> {
    let response = response.map_err(|_| Refusal::Down)?;
    let answer: Value = response.json().map_err(|_| Refusal::Down)?;

    if response.successful() {
        return Ok(answer);
    }

    let error = &answer["error"];

    let code = error["code"].as_i64().unwrap_or_default();

    if let Some(problem) = problem(code) {
        return Err(Refusal::Stuck(problem));
    }

    Err(match code {
        // The proof is made with the app's secret, so that's the one that's wrong...
        100 if error["message"]
            .as_str()
            .is_some_and(|message| message.contains("appsecret_proof")) =>
        {
            Refusal::BadToken
        }
        0 | 190 => Refusal::BadToken,
        3 | 10 | 200..=299 | 131_005 => Refusal::NotAllowed,
        // Too much for one person, who gets one message in six seconds...
        131_056 => Refusal::ChatTooFast { seconds: 6 },
        4 | 80_007 | 130_429 | 131_048 => Refusal::TooFast { seconds: 60 },
        1 | 2 | 131_000 | 131_016 | 131_057 | 133_004 => Refusal::Down,
        code => Refusal::Rejected(format!("error {code}")),
    })
}

/// What keeps the number from writing to anyone, until whoever it belongs to puts it right at Meta.
pub fn problem(code: i64) -> Option<&'static str> {
    Some(match code {
        33 | 131_045 => "This number isn’t registered at Meta any more. Register it again in WhatsApp Manager.",
        368 | 131_031 => "Meta has restricted this WhatsApp account. WhatsApp Manager says why.",
        131_042 => "Meta can’t charge for messages. Check the payment method in its Billing Hub.",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys() -> Keys {
        Keys {
            phone: "106540352242922".to_owned(),
            account: "102290129340398".to_owned(),
            token: "made-up-for-these-tests".to_owned(),
            secret: "made-up-app-secret".to_owned(),
            greeting: String::new(),
        }
    }

    #[test]
    fn only_what_looks_like_keys_passes() {
        assert!(keys().problem().is_none());

        for wrong in [
            Keys {
                phone: "+49 170 1234567".to_owned(),
                ..keys()
            },
            Keys {
                account: "1/../me".to_owned(),
                ..keys()
            },
            Keys {
                token: "with a space in between".to_owned(),
                ..keys()
            },
        ] {
            assert!(wrong.problem().is_some(), "{wrong:?}");
        }
    }

    #[test]
    fn a_signature_is_only_right_for_its_body() {
        let mut mac = Hmac::<Sha256>::new_from_slice(b"made-up-app-secret").expect("a key");
        mac.update(b"{}");
        let signature = format!("sha256={}", hex(&mac.finalize().into_bytes()));

        assert!(keys().signed(b"{}", &signature));
        assert!(!keys().signed(b"{ }", &signature));

        for wrong in ["", "sha256=", "sha256=zz", "sha256=abc", &signature[7..]] {
            assert!(!keys().signed(b"{}", wrong), "{wrong}");
        }
    }

    #[test]
    fn the_token_only_goes_where_meta_keeps_files() {
        assert!(may_fetch(
            "https://lookaside.fbsbx.com/whatsapp_business/attachments/?mid=1"
        ));

        for elsewhere in [
            "http://lookaside.fbsbx.com/a",
            "https://evilfbsbx.com/a",
            "https://fbsbx.com.example.com/a",
            "https://lookaside.fbsbx.com:99/a",
            "",
        ] {
            assert!(!may_fetch(elsewhere), "{elsewhere}");
        }
    }
}
