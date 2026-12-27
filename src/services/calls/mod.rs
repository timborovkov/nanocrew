//! Phone calls through Twilio, Telnyx or 46elks. The server asks how a call is going, as it does for text messages,
//! and the phone company only opens the line that the sound goes over.

pub mod elks;
pub mod incoming;
pub mod line;
pub mod live;
pub mod numbers;
pub mod talk;
pub mod telnyx;
mod tones;
mod twilio;

use std::collections::BTreeMap;

use laravel::http::client::reqwest::Url;
use laravel::http::header::HeaderValue;

use self::incoming::Answer;
use crate::services::chat_apps::Refusal;

/// How long it rings before nobody seems to be there.
const RING_SECONDS: u32 = 45;

/// How a call is going, as the phone company sees it.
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
    /// Nobody was reached, and nobody says why.
    Unreached,
}

/// A call to make.
pub struct Outgoing<'a> {
    pub to: &'a str,
    /// Where they open the line, starting with `wss://`.
    pub line: &'a Url,
    /// What that line shows first, so that nobody else can take the call.
    pub call: &'a str,
    pub token: &'a str,
    /// Where 46elks asks what to do once someone answered. The others are told right away.
    pub answered: &'a str,
    /// They hang up after this, even if this server is gone.
    pub most_seconds: u32,
}

/// The addresses that a phone company needs of us.
pub struct Ours<'a> {
    pub line: &'a Url,
    /// Where to ask about calls to the number.
    pub incoming: &'a str,
}

/// What there is to know about an account once it's set up for calls.
#[derive(Debug, PartialEq, Eq)]
pub struct Prepared {
    pub account: String,
    /// What takes our calls there: an application at Telnyx, a second number at 46elks.
    pub application: Option<String>,
}

/// Something that a phone company sent, to see whether it really did.
pub struct Asked<'a> {
    /// The whole address it went to.
    pub address: &'a str,
    pub body: &'a [u8],
    pub fields: &'a BTreeMap<String, String>,
    pub signature: &'a str,
    pub timestamp: &'a str,
    /// The secret in the address.
    pub key: &'a str,
}

/// A call that comes in.
pub struct Told<'a> {
    pub sid: &'a str,
    pub from: &'a str,
    /// What was typed in.
    pub digits: &'a str,
}

/// One of them, ready for calls.
pub enum Api {
    Twilio(crate::services::twilio::Api),
    Telnyx(telnyx::Line),
    Elks(elks::Line),
}

impl Api {
    /// See whether its number is in the account and can call people, and set up what that takes. If it can't, why.
    pub async fn prepare(&self, ours: Option<&Ours<'_>>) -> Result<Result<Prepared, &'static str>, Refusal> {
        // Twilio is told with each call. The others have to know first where they'll find us...
        match (self, ours) {
            (Self::Twilio(api), _) => api.can_call().await.map(|can| {
                can.map(|()| Prepared {
                    account: api.account().to_owned(),
                    application: None,
                })
            }),
            (Self::Telnyx(line), Some(ours)) => line.prepare(ours).await,
            (Self::Elks(line), Some(ours)) => line.prepare(ours).await,
            (_, None) => Ok(Err(
                "This server can’t be reached from outside. Its address, APP_URL, has to begin with https://.",
            )),
        }
    }

    /// Ring someone up, and return their name for the call.
    pub async fn ring(&self, call: &Outgoing<'_>) -> Result<String, Refusal> {
        match self {
            Self::Twilio(api) => api.ring(call).await,
            Self::Telnyx(line) => line.ring(call).await,
            Self::Elks(line) => line.ring(call).await,
        }
    }

    /// How it's going. Returns nothing for a word that isn't known.
    pub async fn state(&self, sid: &str) -> Result<Option<State>, Refusal> {
        match self {
            Self::Twilio(api) => api.state(sid).await,
            Self::Telnyx(line) => line.state(sid).await,
            Self::Elks(line) => line.state(sid).await,
        }
    }

    /// End a call. It's fine if it's over already.
    pub async fn hang_up(&self, sid: &str) -> Result<(), Refusal> {
        match self {
            Self::Twilio(api) => api.hang_up(sid).await,
            Self::Telnyx(line) => line.hang_up(sid).await,
            // It has no way to do that. Closing the line ends one, and one that still rings is turned away once
            // someone answers...
            Self::Elks(_) => Ok(()),
        }
    }

    /// Have them ask this address about calls to the number.
    pub async fn answer_at(&self, address: &str) -> Result<(), Refusal> {
        match self {
            Self::Twilio(api) => api.answer_at(address).await,
            Self::Telnyx(line) => line.answer().await,
            Self::Elks(line) => line.answer_at(address).await,
        }
    }

    /// Don't have them ask this address any more. Whatever else someone set up there stays.
    pub async fn stop_answering_at(&self, address: &str) -> Result<(), Refusal> {
        match self {
            Self::Twilio(api) => api.stop_answering_at(address).await,
            Self::Telnyx(line) => line.stop_answering().await,
            Self::Elks(line) => line.stop_answering_at(address).await,
        }
    }

    /// Whether they sent this.
    pub fn sent(&self, asked: &Asked<'_>) -> bool {
        match self {
            Self::Twilio(api) => api.signed(asked.address, asked.fields, asked.signature),
            Self::Telnyx(line) => line.api.keys.signed(asked.body, asked.timestamp, asked.signature),
            Self::Elks(line) => line.api.keys.knows(asked.key),
        }
    }

    /// What they say about someone who calls.
    pub fn told<'a>(&self, fields: &'a BTreeMap<String, String>) -> Told<'a> {
        let read = |name: &str| fields.get(name).map(String::as_str).unwrap_or_default();
        let (sid, from, typed) = match self {
            Self::Twilio(_) | Self::Telnyx(_) => ("CallSid", "From", "Digits"),
            Self::Elks(_) => ("callid", "from", "result"),
        };

        Told {
            sid: read(sid),
            from: read(from),
            // 46elks says "failed" if there are none...
            digits: Some(read(typed))
                .filter(|typed| typed.bytes().all(|byte| byte.is_ascii_digit()))
                .unwrap_or_default(),
        }
    }

    /// Put an answer as they read it, with what that is.
    pub fn put(&self, answer: &Answer<'_>) -> (HeaderValue, String) {
        const XML: HeaderValue = HeaderValue::from_static("text/xml; charset=utf-8");

        match self {
            Self::Twilio(_) => (XML, twilio::twiml(answer)),
            Self::Telnyx(_) => (XML, telnyx::texml(answer)),
            Self::Elks(line) => (
                HeaderValue::from_static("application/json"),
                line.actions(answer).to_string(),
            ),
        }
    }
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}
