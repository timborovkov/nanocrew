//! Where web searches go. Each service has a file of its own, with what it's asked and how its answer
//! is read. None of them is ever asked twice for one search, and none stands in for another.

pub mod built_in;
pub mod firecrawl;
pub mod keenable;
pub mod monid;
pub mod searxng;
pub mod treg;

use std::error::Error;
use std::time::Duration;

use laravel::http::client::reqwest::header::HeaderMap;
use laravel::http::client::reqwest::redirect::Policy;
use laravel::http::client::{self, PendingRequest, reqwest};
use laravel::stream::StreamExt;
use laravel::time::ToSpan;
use serde::Serialize;
use serde_json::Value;

/// How many results a search gets.
pub const RESULTS: usize = 8;

const MAX_TITLE_CHARS: usize = 200;
const MAX_TEXT_CHARS: usize = 600;
const MAX_ADDRESS_CHARS: usize = 2000;

const MAX_ANSWER_BYTES: usize = 2 * 1024 * 1024;
/// Reading a page takes a service longer than finding some.
const TIMEOUT: Duration = Duration::from_secs(60);

/// The most one request may cost at a marketplace, in dollars. Most take a tenth of a cent.
const MAX_COST: f64 = 0.01;

/// A page a search found, in the words of whoever wrote it.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Found {
    pub title: String,
    pub address: String,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
}

impl Found {
    /// Nothing without a normal web address.
    fn new(title: &str, address: &str, text: &str, date: Option<&str>) -> Option<Self> {
        let address = address.trim();
        // SearXNG may give one without a site in it, which a browser would read as another site...
        let is_usual = ["https://", "http://"].iter().any(|scheme| {
            address
                .strip_prefix(scheme)
                .is_some_and(|rest| rest.starts_with(|c: char| c.is_alphanumeric() || c == '['))
        });
        let short = |text: &str, chars| text.trim().chars().take(chars).collect::<String>();

        (is_usual && address.len() <= MAX_ADDRESS_CHARS).then(|| Self {
            title: short(title, MAX_TITLE_CHARS),
            address: address.to_owned(),
            text: short(text, MAX_TEXT_CHARS),
            date: date.map(|date| short(date, 40)).filter(|date| !date.is_empty()),
        })
    }
}

/// A list in an answer, or why it isn't one.
fn found(service: &str, list: &Value, read: impl Fn(&Value) -> Option<Found>) -> Result<Vec<Found>, String> {
    let list = list.as_array().ok_or_else(|| unreadable(service))?;

    Ok(list.iter().filter_map(read).take(RESULTS).collect())
}

/// What a service that may charge for it gave back.
pub struct Lookup<T> {
    pub found: T,
    /// What it cost, if the service said so.
    pub cost: Option<String>,
}

/// A page that a service read.
pub struct ServicePage {
    /// Where it was in the end, if the service said so.
    pub address: Option<String>,
    pub title: String,
    pub text: String,
}

struct Answer {
    service: &'static str,
    status: u16,
    headers: HeaderMap,
    /// How long it wants to be left alone, in seconds.
    retry_after: Option<u64>,
    body: Value,
}

/// Whether someone pays for a request.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Charge {
    Free,
    Paid,
}

/// Send one request. Its answer may be no, but something came back.
async fn ask(service: &'static str, charge: Charge, request: PendingRequest) -> Result<Answer, String> {
    ask_within(TIMEOUT, service, charge, request).await
}

async fn ask_within(
    limit: Duration,
    service: &'static str,
    charge: Charge,
    request: PendingRequest,
) -> Result<Answer, String> {
    let not_done = |why: &str| format!("{service} {why}, so this wasn't done.");
    let failed = |why: &str| match charge {
        Charge::Free => not_done(why),
        Charge::Paid => may_have_cost(&format!("{service} {why}, so there are no results.")),
    };

    let asked = async {
        let response = request
            .header("accept", "application/json")
            .timeout(60.seconds())
            // A key or someone's words would go along to wherever it leads...
            .configure_transport(|transport| transport.redirect(Policy::none()))
            .stream()
            .await
            .map_err(|error| match charge {
                Charge::Paid if error.is_timeout() && may_have_arrived(&error) => failed("took too long to answer"),
                Charge::Paid if may_have_arrived(&error) => failed("broke off without an answer"),
                _ => not_done("couldn't be reached"),
            })?;
        let status = response.status().as_u16();
        let headers = response.headers().clone();
        let retry_after = response
            .header("retry-after")
            .and_then(|after| after.trim().parse().ok());
        let mut chunks = response.chunks();
        let mut bytes = Vec::new();

        while let Some(chunk) = chunks.next().await {
            bytes.extend_from_slice(&chunk.map_err(|_| failed("broke off its answer"))?);

            if bytes.len() > MAX_ANSWER_BYTES {
                return Err(failed("sent too much"));
            }
        }

        Ok(Answer {
            service,
            status,
            headers,
            retry_after,
            body: serde_json::from_slice(&bytes).unwrap_or_default(),
        })
    };

    tokio::time::timeout(limit, asked)
        .await
        .map_err(|_| failed("took too long to answer"))?
}

/// Whether a request without an answer may have got there, and been paid for.
fn may_have_arrived(error: &client::Error) -> bool {
    match error.source().and_then(|cause| cause.downcast_ref::<reqwest::Error>()) {
        Some(cause) => !cause.is_connect(),
        None => error.is_timeout(),
    }
}

fn may_have_cost(what: &str) -> String {
    format!("{what} It may still have cost something, so don't simply try it again.")
}

impl Answer {
    /// What came back, or what to tell the nano. A service's own words stay out of it, because they
    /// may say more than a nano should know.
    fn accepted(self) -> Result<Value, String> {
        let service = self.service;

        match self.status {
            200..=299 => Ok(self.body),
            429 => Err(format!(
                "{service} takes no more requests from here for now, so this wasn't done.{}",
                self.retry_after.map(wait).unwrap_or_default()
            )),
            status => Err(format!("{service} answered with error {status}, so this wasn't done.")),
        }
    }

    /// The same, from a service that wants a key and money.
    fn paid(self) -> Result<Value, String> {
        let service = self.service;

        match self.status {
            401 | 403 => Err(format!(
                "{service} refused, so this wasn't done. Its key may be wrong or missing. Whoever installed Nanocrew \
                 can enter one in Settings, under Apps > Web search."
            )),
            402 => Err(format!(
                "There's no credit left at {service}, so this wasn't done. Tell your owner."
            )),
            _ => self.accepted(),
        }
    }
}

fn wait(seconds: u64) -> String {
    match seconds.div_ceil(60) {
        0 | 1 => " Try again in a minute.".to_owned(),
        minutes => format!(" It may work again in {minutes} minutes."),
    }
}

fn unreadable(service: &str) -> String {
    format!("{service} sent an answer Nanocrew can't read, so there are no results.")
}

fn too_expensive(service: &str) -> String {
    format!("This would cost more than ${MAX_COST} at {service}, so it wasn't done.")
}

/// From millionths of a dollar, without zeros nobody needs.
fn dollars(millionths: u64) -> Option<String> {
    let amount = format!("{}.{:06}", millionths / 1_000_000, millionths % 1_000_000);
    let short = amount.trim_end_matches('0');

    (millionths > 0).then(|| format!("${short:0<4}"))
}

/// The first of these that has text in it, on its own or in a list.
fn first(value: &Value, names: &[&str]) -> Option<String> {
    names.iter().find_map(|name| {
        let text = match &value[*name] {
            Value::String(text) => text.clone(),
            Value::Array(parts) => parts.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("\n"),
            _ => return None,
        };

        (!text.trim().is_empty()).then_some(text)
    })
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tracing::field::{Field, Visit};
    use tracing::span::{Attributes, Id, Record};
    use tracing::{Event, Metadata, Subscriber};

    use super::*;

    /// All that anything would log, at every level.
    #[derive(Clone, Default)]
    struct Logged(Arc<Mutex<String>>);

    impl Visit for Logged {
        fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
            let mut logged = self.0.lock().expect("the log");
            logged.push_str(&format!("{field}={value:?}\n"));
        }
    }

    impl Subscriber for Logged {
        fn enabled(&self, _: &Metadata<'_>) -> bool {
            true
        }

        fn new_span(&self, span: &Attributes<'_>) -> Id {
            span.record(&mut self.clone());

            Id::from_u64(1)
        }

        fn record(&self, _: &Id, values: &Record<'_>) {
            values.record(&mut self.clone());
        }

        fn record_follows_from(&self, _: &Id, _: &Id) {}

        fn event(&self, event: &Event<'_>) {
            event.record(&mut self.clone());
        }

        fn enter(&self, _: &Id) {}

        fn exit(&self, _: &Id) {}
    }

    /// A server on this machine that answers everything the same, and what it heard.
    async fn server(answer: String) -> (String, tokio::sync::mpsc::UnboundedReceiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
        let address = format!("http://{}", listener.local_addr().expect("its address"));
        let (heard, hears) = tokio::sync::mpsc::unbounded_channel();

        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let mut request = vec![0; 8192];
                let length = stream.read(&mut request).await.unwrap_or_default();
                let _ = heard.send(String::from_utf8_lossy(&request[..length]).into_owned());
                let _ = stream.write_all(answer.as_bytes()).await;
            }
        });

        (address, hears)
    }

    #[test]
    fn a_price_is_short() {
        for (millionths, price) in [
            (0, None),
            (890, Some("$0.00089")),
            (10_000, Some("$0.01")),
            (100_000, Some("$0.10")),
            (1_000_000, Some("$1.00")),
        ] {
            assert_eq!(dollars(millionths).as_deref(), price);
        }
    }

    #[test]
    fn a_key_never_follows_a_redirect() {
        let app = crate::testing::create();

        tokio::runtime::Runtime::new()
            .expect("a runtime")
            .block_on(app.scope(follow_redirects));
    }

    async fn follow_redirects() {
        let body = "HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}";

        for status in [
            "301 Moved",
            "302 Found",
            "307 Temporary Redirect",
            "308 Permanent Redirect",
        ] {
            let (elsewhere, mut others) = server(body.to_owned()).await;
            let (service, mut own) = server(format!(
                "HTTP/1.1 {status}\r\nlocation: {elsewhere}/\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
            ))
            .await;
            let request = client::post(&service)
                .configure_transport(client::reqwest::ClientBuilder::no_proxy)
                .header("x-treg-token", "not-a-key")
                .json(serde_json::json!({ "q": "oats" }));

            let answer = ask("Treg", Charge::Paid, request).await.and_then(Answer::paid);

            assert!(own.try_recv().is_ok_and(|heard| heard.contains("not-a-key")));
            assert!(others.try_recv().is_err(), "{status}");
            assert!(answer.is_err_and(|reason| reason.contains("answered with error 30")));
        }
    }

    #[test]
    fn what_may_have_been_paid_for_is_not_called_undone() {
        let app = crate::testing::create();

        tokio::runtime::Runtime::new()
            .expect("a runtime")
            .block_on(app.scope(lose_answers));
    }

    async fn lose_answers() {
        // It takes the request, and never says anything...
        let hangs = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
        let hanging = format!("http://{}", hangs.local_addr().expect("its address"));
        let (silent, _silent) = server(String::new()).await;
        let (halfway, _halfway) = server("HTTP/1.1 200 OK\r\ncontent-length: 100\r\n\r\n{".to_owned()).await;
        let (endless, _endless) = server(format!(
            "HTTP/1.1 200 OK\r\nconnection: close\r\n\r\n{}",
            " ".repeat(MAX_ANSWER_BYTES + 1)
        ))
        .await;
        let gone = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
        let nowhere = format!("http://{}", gone.local_addr().expect("its address"));
        drop(gone);

        let asked = async |address: &str, seconds, charge| {
            let request = client::post(address)
                .configure_transport(client::reqwest::ClientBuilder::no_proxy)
                .json(serde_json::json!({ "q": "oats" }));

            ask_within(Duration::from_secs(seconds), "Monid", charge, request)
                .await
                .err()
                .expect("no answer")
        };

        for (address, seconds, why) in [
            (&hanging, 1, "took too long to answer"),
            (&silent, 60, "broke off without an answer"),
            (&halfway, 60, "broke off its answer"),
            (&endless, 60, "sent too much"),
        ] {
            assert_eq!(
                asked(address, seconds, Charge::Paid).await,
                format!(
                    "Monid {why}, so there are no results. It may still have cost something, so don't simply try it \
                     again."
                )
            );
            assert!(
                asked(address, seconds, Charge::Free)
                    .await
                    .ends_with("so this wasn't done.")
            );
        }

        assert_eq!(
            asked(&nowhere, 60, Charge::Paid).await,
            "Monid couldn't be reached, so this wasn't done."
        );
    }

    #[test]
    fn a_key_is_never_logged() {
        let app = crate::testing::create();
        let logged = Logged::default();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime");

        tracing::subscriber::with_default(logged.clone(), || {
            runtime.block_on(app.scope(async || {
                let refusal = "HTTP/1.1 401 Unauthorized\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}";
                let (service, mut heard) = server(refusal.to_owned()).await;
                let request = client::post(&service)
                    .configure_transport(client::reqwest::ClientBuilder::no_proxy)
                    .header("authorization", "Bearer not-a-key")
                    .json(serde_json::json!({ "q": "oats" }));

                let answer = ask("Monid", Charge::Paid, request).await.and_then(Answer::paid);

                assert!(answer.is_err_and(|reason| !reason.contains("not-a-key")));
                assert!(heard.try_recv().is_ok_and(|heard| heard.contains("not-a-key")));
                tracing::info!("the end");
            }));
        });

        let logged = logged.0.lock().expect("the log");
        assert!(logged.contains("the end") && !logged.contains("not-a-key"), "{logged}");
    }
}
