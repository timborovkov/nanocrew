//! What went wrong in Nanocrew: counted for the usage report, and sent to the install's own Sentry if it has one.
//!
//! An error can quote what someone wrote, such as an answer that isn't JSON. So the counts have only its type and
//! where it was in our code, and Sentry gets a message only if we wrote it ourselves.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use laravel::http::client;
use laravel::http::client::reqwest::redirect::Policy;
use laravel::task;
use laravel::time::ToSpan;
use serde_json::{Value, json};
use tokio::sync::Semaphore;
use url::Url;

use crate::ai::RunFailure;
use crate::config::services::Sentry;
use crate::services::imports::secrets;

const CLIENT: &str = concat!("nanocrew/", env!("CARGO_PKG_VERSION"));
const ELSEWHERE: &str = "elsewhere";
/// How many different errors to count between two reports.
const MAX_KINDS: usize = 200;
/// Something that fails every second would use up what a free account may send.
const PAUSE: Duration = Duration::from_mins(10);
const MAX_MESSAGE: usize = 1_000;
const MAX_SENDING: usize = 20;
/// Whatever takes longer to look through goes without its message.
const TIME_TO_CLEAN: Duration = Duration::from_secs(10);

/// One kind of error: its type, and where in our code it was.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Kind {
    pub name: String,
    pub place: String,
}

/// One for each server, which all errors pass.
#[derive(Clone, Default)]
pub struct ErrorReports(Arc<Mutex<Seen>>);

#[derive(Default)]
struct Seen {
    counts: HashMap<Kind, u64>,
    /// By `issue`.
    sent: HashMap<Vec<String>, Instant>,
}

static SENDING: Semaphore = Semaphore::const_new(MAX_SENDING);

impl ErrorReports {
    /// Count an error, and send it on if someone wants to see them. A model that doesn't answer is only counted,
    /// because that's nothing to fix, and its person reads it in the chat if nothing helped.
    pub fn take(&self, error: &laravel::Error) {
        let kind = kind_of(error);

        self.put_back([(kind.clone(), 1)]);

        if RunFailure::is_to_be_expected(error) {
            return;
        }

        let Some(dsn) = laravel::config()
            .section::<Sentry>()
            .dsn
            .as_deref()
            .and_then(Dsn::parse)
        else {
            return;
        };

        if self.was_just_sent(issue(&kind, error)) {
            return;
        }

        let error = error.clone();

        task::spawn(async move {
            // It's only one more of many then...
            let Ok(_turn) = SENDING.try_acquire() else { return };

            // Never reported, or it would send itself again...
            if let Err(reason) = send(&dsn, &kind, error).await {
                tracing::warn!(reason, "couldn't send an error to Sentry");
            }
        });
    }

    /// All there is so far, which starts over then.
    pub fn take_counts(&self) -> Vec<(Kind, u64)> {
        std::mem::take(&mut self.seen().counts).into_iter().collect()
    }

    pub fn counts(&self) -> Vec<(Kind, u64)> {
        self.seen()
            .counts
            .iter()
            .map(|(kind, times)| (kind.clone(), *times))
            .collect()
    }

    /// For counts that didn't get anywhere.
    pub fn put_back(&self, counts: impl IntoIterator<Item = (Kind, u64)>) {
        let mut seen = self.seen();

        for (kind, times) in counts {
            if seen.counts.len() < MAX_KINDS || seen.counts.contains_key(&kind) {
                *seen.counts.entry(kind).or_default() += times;
            }
        }
    }

    fn was_just_sent(&self, issue: Vec<String>) -> bool {
        let mut seen = self.seen();
        seen.sent.retain(|_, sent| sent.elapsed() < PAUSE);

        if seen.sent.contains_key(&issue) {
            return true;
        }

        seen.sent.insert(issue, Instant::now());

        false
    }

    fn seen(&self) -> std::sync::MutexGuard<'_, Seen> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn kind_of(error: &laravel::Error) -> Kind {
    let place = line_of(error).map(|(file, line)| format!("{file}:{line}"));

    Kind {
        name: error.type_name().to_owned(),
        place: place.unwrap_or_else(|| ELSEWHERE.to_owned()),
    }
}

/// Where in our code it was. The frames of a release have no lines, because those would more than double its size.
fn line_of(error: &laravel::Error) -> Option<(String, u32)> {
    let (file, line) = match error.location() {
        Some(at) => (at.file().to_owned(), at.line()),
        None if error.type_name().ends_with("::Panic") => line_of_panic(&error.to_string())?,
        None => return None,
    };

    file.starts_with("src/").then_some((file, line))
}

/// A panic only says it in its text: `panic at src/app.rs:12:5: what it said`.
fn line_of_panic(text: &str) -> Option<(String, u32)> {
    let mut parts = text.strip_prefix("panic at ")?.splitn(3, ':');

    Some((parts.next()?.to_owned(), parts.next()?.parse().ok()?))
}

/// What Sentry shows as one. What a provider turned down has the same type and place, so its status and code count too.
fn issue(kind: &Kind, error: &laravel::Error) -> Vec<String> {
    let mut issue = vec![kind.name.clone(), kind.place.clone()];

    if let Some(failure) = error.downcast_ref::<RunFailure>() {
        issue.push(failure.to_string());
    }

    issue
}

/// What to say about an error, if we wrote it. Everyone else's can quote anything.
fn message(error: &laravel::Error) -> Option<String> {
    let name = error.type_name();
    let is_ours = error.is::<RunFailure>() || name.starts_with("app::") || name.ends_with("error::Message");

    if !is_ours {
        return None;
    }

    let mut text: String = error.to_string().chars().take(MAX_MESSAGE).collect();
    secrets::leave_out(&mut text, Instant::now() + TIME_TO_CLEAN)?;

    Some(text)
}

/// Where a project of Sentry's takes errors, or one of a service that speaks like it.
struct Dsn {
    address: String,
    key: String,
}

impl Dsn {
    fn parse(dsn: &str) -> Option<Self> {
        let url = Url::parse(dsn).ok()?;
        let (path, project) = url.path().rsplit_once('/')?;
        let port = url.port().map(|port| format!(":{port}")).unwrap_or_default();

        if !matches!(url.scheme(), "http" | "https") || url.username().is_empty() || project.is_empty() {
            return None;
        }

        Some(Self {
            address: format!(
                "{}://{}{port}{path}/api/{project}/envelope/",
                url.scheme(),
                url.host_str()?
            ),
            key: url.username().to_owned(),
        })
    }
}

/// Who gets this install's errors, if anyone does.
pub fn host() -> Option<String> {
    let config = laravel::config();
    let dsn = config.section::<Sentry>().dsn.as_deref()?;

    Dsn::parse(dsn)?;

    Url::parse(dsn).ok()?.host_str().map(ToOwned::to_owned)
}

async fn send(dsn: &Dsn, kind: &Kind, error: laravel::Error) -> Result<(), String> {
    let id = laravel::str::uuid().simple().to_string();
    let now = laravel::now().timestamp().to_string();
    let event = task::spawn_blocking({
        let (id, now, kind) = (id.clone(), now.clone(), kind.clone());

        move || event(&id, &now, &kind, &error)
    })
    .await
    .map_err(|_| "it couldn't be put into words".to_owned())?;
    let envelope = format!(
        "{}\n{}\n{event}\n",
        json!({ "event_id": id, "sent_at": now }),
        json!({ "type": "event" })
    );

    let response = client::post(&dsn.address)
        .header(
            "x-sentry-auth",
            format!(
                "Sentry sentry_version=7, sentry_client={CLIENT}, sentry_key={}",
                dsn.key
            ),
        )
        .body(envelope, "application/x-sentry-envelope")
        .configure_transport(|transport| transport.redirect(Policy::none()))
        .total_timeout(15.seconds())
        .await
        .map_err(|_| "it couldn't be reached".to_owned())?;

    match response.successful() {
        true => Ok(()),
        false => Err(format!("it answered {}", response.status())),
    }
}

/// An error as Sentry wants it. It has nothing about who it happened to, what they asked for or this machine.
fn event(id: &str, now: &str, kind: &Kind, error: &laravel::Error) -> Value {
    let frames = frames(error);
    let environment = laravel::config().section::<Sentry>().environment.clone();

    json!({
        "event_id": id,
        "timestamp": now,
        // What Sentry calls Rust. It files anything it doesn't know under "other"...
        "platform": "native",
        "level": "error",
        "release": concat!("nanocrew@", env!("CARGO_PKG_VERSION")),
        "environment": environment.unwrap_or_else(|| "production".to_owned()),
        "transaction": kind.place,
        "fingerprint": issue(kind, error),
        "exception": { "values": [{
            "type": kind.name,
            "value": message(error).unwrap_or_else(|| format!("at {}", kind.place)),
            "stacktrace": (!frames.is_empty()).then(|| json!({ "frames": frames })),
        }] },
    })
}

/// The way to it, with the call that failed last, as Sentry wants it.
fn frames(error: &laravel::Error) -> Vec<Value> {
    // The framework goes by files alone, and takes some of the system's own C code for ours...
    let is_ours = |function: &str| function.starts_with("app::") || function.starts_with("<app::");
    let mut line = line_of(error);
    let mut frames: Vec<Value> = error
        .frames()
        .into_iter()
        .map(|frame| {
            let in_app = frame.function.as_deref().is_some_and(is_ours);
            let (file, number) = match line.take_if(|_| in_app) {
                Some((file, line)) => (Some(file), Some(line)),
                None => (frame.file, frame.line),
            };

            json!({ "function": frame.function, "filename": file, "lineno": number, "in_app": in_app })
        })
        .collect();

    // None of them was ours, or there are none...
    if let Some((file, line)) = line {
        frames.insert(0, json!({ "filename": file, "lineno": line, "in_app": true }));
    }

    frames.reverse();

    frames
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dsn_says_where_errors_go() {
        let address = |dsn: &str| Dsn::parse(dsn).map(|dsn| (dsn.address, dsn.key));
        let some = |address: &str, key: &str| Some((address.to_owned(), key.to_owned()));

        assert_eq!(
            address("https://abc@o1.ingest.de.sentry.io/42"),
            some("https://o1.ingest.de.sentry.io/api/42/envelope/", "abc")
        );
        assert_eq!(
            address("http://abc@errors.test:9000/under/7"),
            some("http://errors.test:9000/under/api/7/envelope/", "abc")
        );

        for wrong in ["", "abc", "https://o1.ingest.sentry.io/42", "https://abc@sentry.io/"] {
            assert_eq!(address(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_panic_says_where_it_was() {
        assert_eq!(
            line_of_panic("panic at src/app.rs:12:5: went: wrong"),
            Some(("src/app.rs".to_owned(), 12))
        );
        assert_eq!(line_of_panic("panic: went wrong"), None);
    }

    #[test]
    fn only_our_own_words_go_along() {
        let quoting: laravel::Error = serde_json::from_str::<bool>("\"what someone wrote\"")
            .expect_err("no bool")
            .into();
        let ours = laravel::Error::msg("The list answered 500. password: hunter2-Xy9");

        assert_eq!(message(&quoting), None);
        assert!(message(&ours).is_some_and(|text| text.starts_with("The list") && !text.contains("hunter2")));
    }
}
