//! Services that send someone into a Zoom, Google Meet or Microsoft Teams meeting and write down what's said.
//! Nothing here runs without a key, which only whoever runs the install can enter.
//!
//! None of them has to reach Nanocrew: it asks how far a visit is, so this also works at home.

pub mod link;
mod recall;
mod vexa;

use std::time::Duration;

use futures_util::StreamExt;
use laravel::http::client::PendingRequest;
use laravel::http::client::reqwest::redirect::Policy;
use serde_json::Value;
use tokio::time::timeout;

use self::link::Link;
use crate::models::{Meeting, MeetingService};
use crate::services::addresses::Address;

const TIMEOUT: Duration = Duration::from_secs(30);
/// What's said in a day with every word's time would fit.
const MAX_ANSWER_BYTES: usize = 48 * 1024 * 1024;
const MAX_NAME_CHARS: usize = 80;

/// How long it waits to be let in, and for someone else to come.
const PATIENCE: Duration = Duration::from_mins(10);
/// The longest it stays.
pub const LONGEST: Duration = Duration::from_hours(4);

/// One service, with a key for it.
pub struct Service {
    kind: MeetingService,
    address: String,
    key: String,
}

/// How far a visit is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seen {
    Joining,
    Waiting,
    Listening,
    /// It's out again, with a reason if it never got in.
    Over(Option<&'static str>),
}

/// What was said, as far as it's known.
#[derive(Debug, PartialEq)]
pub enum Said {
    NotYet,
    All(Vec<Line>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Seconds since the start.
    pub at: f64,
    /// Empty if nobody knows.
    pub speaker: String,
    pub text: String,
}

/// Where a visit is, once the service took it on.
pub struct Visit {
    pub id: String,
    /// What the service calls the meeting, if it has a name of its own for it.
    pub code: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Trouble {
    BadKey,
    Gone,
    /// It said no, and why.
    Refused(String),
    /// Nobody knows what came of it.
    Unclear(String),
}

impl Trouble {
    pub fn explain(self, service: MeetingService) -> String {
        let name = service.label();

        match self {
            Self::BadKey => format!("{name} doesn’t take the API key from Settings."),
            Self::Gone => format!("{name} doesn’t know that meeting any more."),
            Self::Refused(reason) | Self::Unclear(reason) => reason,
        }
    }
}

impl Service {
    pub fn new(kind: MeetingService, address: String, key: String) -> Self {
        Self { kind, address, key }
    }

    /// Whether the key works, and the address it works at.
    pub async fn check(kind: MeetingService, address: &str, key: &str) -> Result<String, Trouble> {
        match kind {
            MeetingService::OwnVexa => vexa::check(&Self::new(kind, address.to_owned(), key.to_owned())).await,
            MeetingService::Vexa => vexa::check(&Self::new(kind, vexa::CLOUD.to_owned(), key.to_owned())).await,
            MeetingService::Recall => recall::find_region(key).await,
        }
    }

    /// Send someone in under this name. `ours` is what this visit is called here.
    pub async fn send(&self, link: &Link, name: &str, ours: u64) -> Result<Visit, Trouble> {
        let name = shown_name(name);

        match self.kind {
            MeetingService::Recall => recall::send(self, link, &name, ours).await,
            _ => vexa::send(self, link, &name).await,
        }
    }

    pub async fn look(&self, visit: &str) -> Result<Seen, Trouble> {
        match self.kind {
            MeetingService::Recall => recall::look(self, visit).await,
            _ => vexa::look(self, visit).await,
        }
    }

    /// Have it leave. It's fine if it already did, and if nobody knows whether it ever went in.
    pub async fn leave(&self, meeting: &Meeting) -> Result<(), Trouble> {
        let left = match self.kind {
            MeetingService::Recall => recall::leave(self, meeting).await,
            _ => vexa::leave(self, meeting).await,
        };

        match left {
            Err(Trouble::Gone) => Ok(()),
            left => left,
        }
    }

    /// What was said, once it's over.
    pub async fn said(&self, visit: &str) -> Result<Said, Trouble> {
        match self.kind {
            MeetingService::Recall => recall::said(self, visit).await,
            _ => vexa::said(self, visit).await,
        }
    }

    /// Delete what the service still has.
    pub async fn forget(&self, visit: &str) -> Result<(), Trouble> {
        let forgotten = match self.kind {
            MeetingService::Recall => recall::forget(self, visit).await,
            _ => vexa::forget(self, visit).await,
        };

        match forgotten {
            Err(Trouble::Gone) => Ok(()),
            forgotten => forgotten,
        }
    }

    fn at(&self, path: &str) -> String {
        format!("{}{path}", self.address)
    }

    async fn ask(&self, request: PendingRequest) -> Result<Value, Trouble> {
        let own = Address::parse(&self.address, self.kind == MeetingService::OwnVexa);
        let (header, reach) = own.map_err(|problem| Trouble::Refused(problem.to_owned()))?.guard();
        let (key_header, key) = match self.kind {
            MeetingService::Recall => ("authorization", format!("Token {}", self.key)),
            _ => ("x-api-key", self.key.clone()),
        };

        ask(self.kind, request.header(header, reach).header(key_header, &key)).await
    }
}

/// Everyone in the meeting should see that this isn't a person.
fn shown_name(name: &str) -> String {
    let name: String = name.chars().filter(|c| !c.is_control()).take(MAX_NAME_CHARS).collect();

    format!("{} (AI notes)", name.trim())
}

async fn ask(kind: MeetingService, request: PendingRequest) -> Result<Value, Trouble> {
    let name = kind.label();
    let unclear = |why: &str| Trouble::Unclear(format!("{name} {why}. Try again in a moment."));
    let asked = async {
        let response = request
            .header("accept", "application/json")
            // The key would go along to wherever it leads...
            .configure_transport(|transport| transport.redirect(Policy::none()))
            .stream()
            .await
            .map_err(|_| unclear("couldn’t be reached"))?;
        let status = response.status().as_u16();
        let mut chunks = response.chunks();
        let mut bytes = Vec::new();

        while let Some(chunk) = chunks.next().await {
            bytes.extend_from_slice(&chunk.map_err(|_| unclear("broke off its answer"))?);

            if bytes.len() > MAX_ANSWER_BYTES {
                return Err(unclear("sent too much"));
            }
        }

        let body: Value = serde_json::from_slice(&bytes).unwrap_or_default();

        match status {
            200..=299 => Ok(body),
            401 => Err(Trouble::BadKey),
            404 => Err(Trouble::Gone),
            400..=499 | 503 | 507 => Err(Trouble::Refused(refusal(name, status, &body))),
            status => Err(unclear(&format!("answered with error {status}"))),
        }
    };

    timeout(TIMEOUT, asked)
        .await
        .map_err(|_| unclear("took too long to answer"))?
}

/// Both say what's wrong for whoever pays them, in words of their own.
fn refusal(name: &str, status: u16, body: &Value) -> String {
    match status {
        402 => return format!("{name} says that its credit is used up."),
        409 => return format!("{name} is in that meeting already."),
        429 | 507 => return format!("{name} can’t send anyone else right now. Try again in a minute."),
        _ => {}
    }

    let said = ["detail", "message", "error"]
        .iter()
        .find_map(|key| body[key].as_str())
        .map(ToOwned::to_owned)
        // About a field, by its name...
        .or_else(|| {
            let (field, problem) = body.as_object()?.iter().next()?;
            let problem = problem.as_str().or_else(|| problem[0].as_str())?;

            Some(format!("{field}: {problem}"))
        });

    match said {
        Some(said) => {
            let said: String = said.chars().filter(|c| !c.is_control()).take(300).collect();

            format!("{name} refused: {said}")
        }
        None => format!("{name} refused with error {status}."),
    }
}

/// A number or a word that can stand in an address as it is.
fn id(value: &Value) -> Option<String> {
    let id = match value {
        Value::Number(number) => number.to_string(),
        Value::String(text) => text.clone(),
        _ => return None,
    };
    let is_plain =
        (1..=100).contains(&id.len()) && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');

    is_plain.then_some(id)
}

fn unreadable(kind: MeetingService) -> Trouble {
    Trouble::Unclear(format!("{} answered something Nanocrew can’t read.", kind.label()))
}

/// Put what one person said in a row together, unless they paused for long.
fn joined(lines: impl IntoIterator<Item = Line>) -> Vec<Line> {
    const PAUSE_SECONDS: f64 = 60.0;
    const MOST_CHARS: usize = 1_000;

    let mut all: Vec<Line> = Vec::new();

    for line in lines {
        let text = line.text.split_whitespace().collect::<Vec<_>>().join(" ");

        if text.is_empty() {
            continue;
        }

        match all.last_mut() {
            Some(last)
                if last.speaker == line.speaker
                    && line.at - last.at < PAUSE_SECONDS
                    && last.text.len() + text.len() < MOST_CHARS =>
            {
                last.text.push(' ');
                last.text.push_str(&text);
            }
            _ => all.push(Line { text, ..line }),
        }
    }

    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn line(at: f64, speaker: &str, text: &str) -> Line {
        Line {
            at,
            speaker: speaker.to_owned(),
            text: text.to_owned(),
        }
    }

    #[test]
    fn what_someone_says_in_a_row_belongs_together() {
        let said = joined([
            line(1.0, "Ada", "Let’s\nship"),
            line(3.0, "Ada", " it. "),
            line(4.0, "Bo", " "),
            line(5.0, "Bo", "Yes."),
            line(6.0, "Ada", "Good."),
            line(90.0, "Ada", "One more."),
        ]);

        assert_eq!(
            said,
            [
                line(1.0, "Ada", "Let’s ship it."),
                line(5.0, "Bo", "Yes."),
                line(6.0, "Ada", "Good."),
                line(90.0, "Ada", "One more."),
            ]
        );
    }

    #[test]
    fn a_refusal_says_why() {
        for (status, body, why) in [
            (422, json!({ "detail": "bad link" }), "Vexa refused: bad link"),
            (
                400,
                json!({ "meeting_url": ["Not one."] }),
                "Vexa refused: meeting_url: Not one.",
            ),
            (400, json!(null), "Vexa refused with error 400."),
            (402, json!({}), "Vexa says that its credit is used up."),
        ] {
            assert_eq!(refusal("Vexa", status, &body), why);
        }
    }

    #[test]
    fn only_plain_ids_go_into_an_address() {
        assert_eq!(id(&json!(12)), Some("12".to_owned()));
        assert_eq!(id(&json!("a-1")), Some("a-1".to_owned()));
        assert_eq!(id(&json!("../bots")), None);
        assert_eq!(id(&json!("")), None);
    }
}
