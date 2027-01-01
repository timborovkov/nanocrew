//! Text messages through Twilio. The server asks for new ones, because Twilio only calls once and forgets
//! what didn't get through, and so nobody needs a public address.

use std::collections::HashSet;
use std::time::Duration;

use laravel::http::client::reqwest::Url;
use laravel::http::client::{self, PendingRequest, Response};
use laravel::time::{SignedDuration, Timestamp};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::services::chat_apps::{Attached, Incoming, Me, Refusal};

const ADDRESS: &str = "https://api.twilio.com/2010-04-01/Accounts";
const TIMEOUT: Duration = Duration::from_secs(20);

/// What a page of messages holds, and how many pages to look back through.
const PAGE: &str = "100";
const MOST_PAGES: usize = 10;

/// What Twilio itself listens for, to let people opt out and in again. It answers those too, and so does Telnyx.
pub(super) const THEIRS: [&str; 5] = ["start", "unstop", "help", "info", "stopall"];

/// What it takes to use a number.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Keys {
    pub account: String,
    pub token: String,
    /// The number, with a plus and its country.
    pub number: String,
    /// When it was set up, in seconds. What came before isn't for us.
    pub since: i64,
}

/// Whether `sid` is a real Twilio ID with the given two-letter prefix.
pub fn is_sid(sid: &str, prefix: &str) -> bool {
    sid.strip_prefix(prefix)
        .is_some_and(|rest| rest.len() == 32 && rest.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

impl Keys {
    /// What's wrong with them, if that shows without asking.
    pub fn problem(&self) -> Option<&'static str> {
        let is_account = self.account.len() == 34
            && self.account.starts_with("AC")
            && self.account.bytes().all(|byte| byte.is_ascii_alphanumeric());
        let is_token =
            (16..=100).contains(&self.token.len()) && self.token.bytes().all(|byte| byte.is_ascii_alphanumeric());

        if !is_account || !is_token {
            Some("Those don’t look like an Account SID, which starts with AC, and its auth token. Copy both again.")
        } else if !is_number(&self.number) {
            Some("Write the number with a plus and its country, such as +4915112345678.")
        } else {
            None
        }
    }
}

/// Whether it's a whole number, and not a name or a short code that nobody can answer.
pub(super) fn is_number(text: &str) -> bool {
    text.strip_prefix('+')
        .is_some_and(|digits| (7..=15).contains(&digits.len()) && digits.bytes().all(|byte| byte.is_ascii_digit()))
}

pub struct Api {
    keys: Keys,
}

impl Api {
    pub const fn new(keys: Keys) -> Self {
        Self { keys }
    }

    /// Which entry Twilio keeps for this number, if it's in the account.
    pub async fn entry(&self) -> Result<Option<Value>, Refusal> {
        let found = self
            .get("IncomingPhoneNumbers.json", &[("PhoneNumber", &self.keys.number)])
            .await?;

        Ok(found["incoming_phone_numbers"].as_array().and_then(|numbers| {
            numbers
                .iter()
                .find(|number| number["phone_number"] == self.keys.number.as_str())
                .cloned()
        }))
    }

    /// Which number it is, if it's in the account and can do this.
    pub async fn me(&self) -> Result<Result<Me, &'static str>, Refusal> {
        let Some(number) = self.entry().await? else {
            return Ok(Err("That number isn’t in this Twilio account."));
        };

        if number["capabilities"]["sms"] == false {
            return Ok(Err(
                "That number can’t send text messages. Get one at Twilio that has SMS.",
            ));
        }

        Ok(Ok(Me {
            workspace: self.keys.account.clone(),
            workspace_name: number["friendly_name"].as_str().unwrap_or(&self.keys.number).to_owned(),
            app: self.keys.number.clone(),
            bot: self.keys.number.clone(),
        }))
    }

    pub async fn say(&self, chat: &str, text: &str) -> Result<(), Refusal> {
        let address = self.to("Messages.json", &[])?;
        let sent = self
            .ask(client::post(address))
            .form([("From", self.keys.number.as_str()), ("To", chat), ("Body", text)])
            .send()
            .await;

        read(sent).map(drop)
    }

    /// What came in for this number since then, oldest first, except what's known by its id already.
    pub async fn since(&self, earliest: Timestamp, known: &HashSet<String>) -> Result<Vec<Incoming>, Refusal> {
        // Twilio only goes by days here...
        let day: String = earliest.to_string().chars().take(10).collect();
        let mut page = self.to(
            "Messages.json",
            &[("To", &self.keys.number), ("DateSent>", &day), ("PageSize", PAGE)],
        )?;
        let mut new = Vec::new();

        for _ in 0..MOST_PAGES {
            let found = read(self.ask(client::get(page.clone())).send().await)?;
            // They come newest first, so once there's an old one, no page after this has anything new...
            let mut is_last = false;

            for message in found["messages"].as_array().into_iter().flatten() {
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

            match self.next(&found).filter(|_| !is_last) {
                Some(address) => page = address,
                None => break,
            }
        }

        new.reverse();

        Ok(new)
    }

    /// The next page, which is a path in the same account. The token goes along, so nothing else will do.
    fn next(&self, found: &Value) -> Option<Url> {
        let path = found["next_page_uri"].as_str()?;
        let address = Url::parse(ADDRESS).ok()?.join(path).ok()?;
        let ours = format!("{ADDRESS}/{}/", self.keys.account);

        address.as_str().starts_with(&ours).then_some(address)
    }

    pub(super) fn account(&self) -> &str {
        &self.keys.account
    }

    pub(super) fn number(&self) -> &str {
        &self.keys.number
    }

    pub(super) fn token(&self) -> &str {
        &self.keys.token
    }

    pub(super) async fn get(&self, path: &str, inputs: &[(&str, &str)]) -> Result<Value, Refusal> {
        let address = self.to(path, inputs)?;

        read(self.ask(client::get(address)).send().await)
    }

    pub(super) fn to(&self, path: &str, inputs: &[(&str, &str)]) -> Result<Url, Refusal> {
        let mut address = Url::parse(&format!("{ADDRESS}/{}/{path}", self.keys.account)).map_err(|_| Refusal::Down)?;

        if !inputs.is_empty() {
            address.query_pairs_mut().extend_pairs(inputs);
        }

        Ok(address)
    }

    pub(super) fn ask(&self, request: PendingRequest) -> PendingRequest {
        request
            .basic_auth(&self.keys.account, &self.keys.token)
            .timeout(TIMEOUT)
    }
}

pub(super) fn read(response: Result<Response, client::Error>) -> Result<Value, Refusal> {
    let response = response.map_err(|_| Refusal::Down)?;
    let answer = response.json::<Value>();

    if response.successful() {
        return answer.map_err(|_| Refusal::Down);
    }

    let code = answer
        .ok()
        .and_then(|answer| answer["code"].as_i64())
        .unwrap_or_default();

    Err(match (response.status().as_u16(), code) {
        (401, _) | (_, 20_003) => Refusal::BadToken,
        (429, _) => Refusal::TooFast { seconds: 10 },
        (403, _) => Refusal::NotAllowed,
        (500.., _) => Refusal::Down,
        _ => Refusal::Rejected(format!("error {code}")),
    })
}

/// Read a message that someone sent to us.
fn incoming(message: &Value, number: &str) -> Option<Incoming> {
    let from = message["from"].as_str().filter(|from| is_number(from))?;

    if message["direction"] != "inbound" || message["to"] != number {
        return None;
    }

    let at = message["date_created"].as_str().and_then(moment)?;
    let words = message["body"].as_str().unwrap_or_default();

    if THEIRS.contains(&words.trim().to_lowercase().as_str()) {
        return None;
    }

    let pictures = message["num_media"]
        .as_str()
        .and_then(|count| count.parse().ok())
        .unwrap_or(0);

    Some(Incoming {
        sender: from.to_owned(),
        chat: from.to_owned(),
        message: message["sid"].as_str()?.to_owned(),
        words: words.to_owned(),
        forwarded: false,
        among_others: false,
        pressed: None,
        // They aren't read, so whoever sent one hears that...
        files: (0..pictures.min(1))
            .map(|_| Attached {
                name: "picture".to_owned(),
                address: None,
                size: None,
            })
            .collect(),
        moment: at.as_second().to_string(),
        name: Some(from.to_owned()),
    })
}

/// Read a date such as `Thu, 24 Aug 2023 05:01:45 +0000`.
fn moment(date: &str) -> Option<Timestamp> {
    Timestamp::strptime("%a, %d %b %Y %H:%M:%S %z", date).ok()
}

/// How far back to look for what came in.
pub const LOOK_BACK: SignedDuration = SignedDuration::from_hours(24);
