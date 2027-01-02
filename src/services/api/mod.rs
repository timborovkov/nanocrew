//! Uses the APIs that OpenAPI descriptions tell about, with each operation as a tool. A description is
//! a stranger's words and an answer is outside content, as with an MCP server.
//!
//! The address its owner confirmed is the only place a key ever goes. A description is read without it.

pub mod description;
mod document;
mod files;
mod request;
mod secrets;
mod shapes;
mod steps;

use std::time::Duration;

use axum::body::Bytes;
use laravel::http::client::reqwest::header::{ACCEPT, CONTENT_DISPOSITION, CONTENT_TYPE, HeaderName, USER_AGENT};
use laravel::http::client::reqwest::{Client, Method, Response, Url};
use laravel::task;
use serde_json::{Map, Value};
use tokio::sync::Semaphore;

use request::Prepared;
pub use request::{BODY, FileIn, Operation};
pub use secrets::unescape;
use secrets::{holds_secret, without_secret};

use crate::services::addresses::{Address, NEEDS_HTTPS, NOT_YOURS};
use crate::services::mcp::{Credential, Failure, Returned, SentFile, Unsent, cut, name_given};
use crate::services::sandbox::MAX_WRITE_BYTES;

const READ_TIMEOUT: Duration = Duration::from_secs(30);
const CALL_TIMEOUT: Duration = Duration::from_secs(90);

/// One of the biggest that people use, for Stripe, is just over eight megabytes.
const MAX_DESCRIPTION_BYTES: usize = 10 * 1024 * 1024;
const MAX_ANSWER_BYTES: usize = 4 * 1024 * 1024;
const MAX_FILE_BYTES: usize = MAX_WRITE_BYTES;

/// How many answers may be cleaned or looked through at once. One that's full of keys takes a lot of memory.
static CLEANING: Semaphore = Semaphore::const_new(2);

/// How many files may be read at once, because each takes up to fifty megabytes of memory meanwhile.
static READING: Semaphore = Semaphore::const_new(4);

const NAME: &str = concat!("nanocrew/", env!("CARGO_PKG_VERSION"));

/// One API, as its owner connected it.
pub struct Api {
    address: Address,
    credential: Credential,
    client: Client,
}

/// Read what's at the address of a description.
pub async fn fetch(address: &Address) -> Result<String, Failure> {
    let sent = async {
        let client = address.transport().map_err(|_| Failure::Unreachable)?;
        let request = client
            .get(&address.url)
            .header(USER_AGENT, NAME)
            .header(ACCEPT, "application/json, application/yaml, text/yaml, */*;q=0.8");
        let response = request.send().await.map_err(|error| read_failure(&error))?;

        match response.status().as_u16() {
            200 => {}
            300..=399 => return Err(Failure::Redirects),
            404 => return Err(Failure::Description("There's nothing at that address.")),
            status => return Err(Failure::Status(status)),
        }

        let bytes = read_body(response, MAX_DESCRIPTION_BYTES).await?;

        String::from_utf8(bytes).map_err(|_| Failure::Description(description::NOT_ONE))
    };

    tokio::time::timeout(READ_TIMEOUT, sent)
        .await
        .unwrap_or(Err(Failure::TimedOut))
}

impl Api {
    pub fn new(address: Address, credential: Credential) -> Result<Self, Failure> {
        Ok(Self {
            client: address.transport().map_err(|_| Failure::Unreachable)?,
            address,
            credential,
        })
    }

    /// The token it's used with, if that's how.
    pub fn token(&self) -> Option<&str> {
        match &self.credential {
            Credential::Bearer(token) => Some(token),
            _ => None,
        }
    }

    /// Do what an operation is for. The `file` is the one it sends, if it does.
    pub async fn call(
        &self,
        operation: &Operation,
        inputs: &Map<String, Value>,
        file: Option<Bytes>,
    ) -> Result<Returned, Failure> {
        let prepared = match operation.prepare(&self.address.url, inputs) {
            Ok(prepared) => prepared,
            Err(reason) => return Ok(refuse(reason)),
        };

        match operation.file {
            Some(way) => self.call_with_file(way, prepared, file).await,
            None => tokio::time::timeout(CALL_TIMEOUT, self.send(prepared))
                .await
                .unwrap_or(Err(Failure::TimedOut)),
        }
    }

    async fn send(&self, prepared: Prepared) -> Result<Returned, Failure> {
        let response = self.ask(prepared).await?;

        self.take(response).await
    }

    async fn ask(&self, prepared: Prepared) -> Result<Response, Failure> {
        let mut request = self
            .client
            .request(prepared.method, prepared.url)
            .header(USER_AGENT, NAME)
            .header(ACCEPT, "application/json, text/*;q=0.9, */*;q=0.8")
            .headers(prepared.headers);

        if let Some((kind, body)) = prepared.body {
            request = request.header(CONTENT_TYPE, kind).body(body);
        }

        let mut request = request.build().map_err(|_| Failure::Unreachable)?;

        // Last, so nothing a model filled in can be sent in its place...
        if let Some((name, value)) = self.credential.header()? {
            request.headers_mut().insert(name, value);
        }

        let response = self.client.execute(request).await.map_err(|error| {
            // Whatever goes wrong later, it may have done something by then...
            match read_failure(&error) {
                Failure::Unreachable if !error.is_connect() => Failure::BrokeOff,
                failure => failure,
            }
        })?;

        if response.status() == 401 && !matches!(self.credential, Credential::None) {
            return Err(Failure::NeedsSignIn);
        }

        Ok(response)
    }

    async fn take(&self, response: Response) -> Result<Returned, Failure> {
        let status = response.status().as_u16();
        let header = |name: HeaderName| {
            let value = response.headers().get(name)?;

            Some(String::from_utf8_lossy(value.as_bytes()).into_owned())
        };
        let kind = header(CONTENT_TYPE).unwrap_or_default().to_ascii_lowercase();
        let disposition = header(CONTENT_DISPOSITION);
        let worked = (200..300).contains(&status);

        let is_file = worked && is_file(&kind, disposition.as_deref());
        // What only turns out to be a file once it's here may be as large as one...
        let may_be_file = is_file || worked && !is_text(&kind);
        let _turn = if may_be_file {
            Some(READING.acquire().await.map_err(|_| Failure::BrokeOff)?)
        } else {
            None
        };

        if is_file {
            return match read_file(response, MAX_FILE_BYTES).await? {
                // Some say that nothing at all is a file...
                Ok(bytes) if bytes.is_empty() => self.read(status, &kind, bytes).await,
                bytes => self.keep(disposition, kind, bytes).await,
            };
        }

        let body = if may_be_file {
            match read_file(response, MAX_FILE_BYTES).await? {
                Ok(body) => body,
                too_large => return self.keep(disposition, kind, too_large).await,
            }
        } else {
            read_body(response, MAX_ANSWER_BYTES).await?
        };

        if worked && str::from_utf8(&body).is_err() {
            return self.keep(disposition, kind, Ok(body)).await;
        }

        if body.len() > MAX_ANSWER_BYTES {
            return Err(Failure::TooLarge);
        }

        self.read(status, &kind, body).await
    }

    /// An answer that is a file, unless the key is in it.
    async fn keep(
        &self,
        disposition: Option<String>,
        kind: String,
        bytes: Result<Vec<u8>, Unsent>,
    ) -> Result<Returned, Failure> {
        let credential = self.credential.clone();
        let file = looked_through(move || {
            let disposition = disposition.map(|given| without_secret(given, &credential));
            // Its name goes by what's in it, so one without anything keeps what it was called...
            let named = |bytes| SentFile::answered(disposition.as_deref(), None, &kind, bytes);

            match bytes {
                Ok(bytes) if holds_secret(&bytes, &credential) => SentFile {
                    bytes: Err(Unsent::HasKey),
                    ..named(bytes)
                },
                Ok(bytes) => named(bytes),
                Err(why) => SentFile {
                    bytes: Err(why),
                    ..named(Vec::new())
                },
            }
        })
        .await
        .map_err(|error| {
            laravel::report(error);

            Failure::BrokeOff
        })?;

        Ok(Returned {
            text: String::new(),
            files: vec![file],
            failed: false,
        })
    }

    async fn read(&self, status: u16, kind: &str, body: Vec<u8>) -> Result<Returned, Failure> {
        let size = body.len();
        let text = match String::from_utf8(body) {
            Ok(text) if !is_binary(kind) => clean(text, self.credential.clone()).await.map_err(|error| {
                laravel::report(error);

                Failure::BrokeOff
            })?,
            _ => format!("[It sent back a file of {size} bytes, which you can't see.]"),
        };

        Ok(match status {
            200..=299 if text.trim().is_empty() => Returned {
                text: format!("Done. It answered with status {status} and nothing else."),
                files: Vec::new(),
                failed: false,
            },
            200..=299 => Returned {
                text,
                files: Vec::new(),
                failed: false,
            },
            300..=399 => Returned {
                text: format!("Status {status}: it points to another address, and Nanocrew doesn't follow that."),
                files: Vec::new(),
                failed: true,
            },
            _ => Returned {
                text: format!("Status {status}\n{text}"),
                files: Vec::new(),
                failed: true,
            },
        })
    }
}

fn refuse(text: impl Into<String>) -> Returned {
    Returned {
        text: text.into(),
        files: Vec::new(),
        failed: true,
    }
}

/// Take the key out of an answer, and what's too much of it.
async fn clean(text: String, credential: Credential) -> laravel::Result<String> {
    looked_through(move || cut(&without_secret(text, &credential))).await
}

/// Look through an answer once there's room for that. A few megabytes take a while, and would hold up others.
async fn looked_through<T: Send + 'static>(look: impl FnOnce() -> T + Send + 'static) -> laravel::Result<T> {
    let room = CLEANING.acquire().await?;

    // Nothing stops this once it has started, so it keeps its place even if whoever asked is gone...
    Ok(task::spawn_blocking(move || {
        let _room = room;

        look()
    })
    .await?)
}

/// Whether an API says that its answer is a file. Some call every answer an attachment, so one without a name
/// or in JSON is still text to read.
fn is_file(kind: &str, disposition: Option<&str>) -> bool {
    let is_attached = disposition.is_some_and(|given| {
        let is_attachment = given
            .get(..10)
            .is_some_and(|start| start.eq_ignore_ascii_case("attachment"));

        is_attachment && name_given(given).is_some()
    });

    is_binary(kind) || is_attached && !kind.contains("json")
}

/// Whether it's a kind that people can read, or none at all.
fn is_text(kind: &str) -> bool {
    kind.is_empty()
        || kind.starts_with("text/")
        || [
            "/json",
            "+json",
            "/xml",
            "+xml",
            "yaml",
            "javascript",
            "x-www-form-urlencoded",
        ]
        .iter()
        .any(|part| kind.contains(part))
}

fn is_binary(kind: &str) -> bool {
    [
        "image/",
        "audio/",
        "video/",
        "font/",
        "application/octet-stream",
        "application/pdf",
        "application/zip",
    ]
    .iter()
    .any(|start| kind.starts_with(start))
        && !kind.contains("svg")
}

/// Like `read_body`, but too large a file is no failure, because the call is done.
async fn read_file(response: Response, limit: usize) -> Result<Result<Vec<u8>, Unsent>, Failure> {
    match read_body(response, limit).await {
        Ok(bytes) => Ok(Ok(bytes)),
        Err(Failure::TooLarge) => Ok(Err(Unsent::TooLarge)),
        Err(failure) => Err(failure),
    }
}

async fn read_body(mut response: Response, limit: usize) -> Result<Vec<u8>, Failure> {
    let mut body = Vec::new();

    while let Some(chunk) = response.chunk().await.map_err(|_| Failure::BrokeOff)? {
        if body.len() + chunk.len() > limit {
            return Err(Failure::TooLarge);
        }

        body.extend_from_slice(&chunk);
    }

    Ok(body)
}

fn read_failure(error: &(dyn std::error::Error + 'static)) -> Failure {
    let mut cause = Some(error);

    while let Some(error) = cause {
        let text = error.to_string();

        if let Some(reason) = [NOT_YOURS, NEEDS_HTTPS].into_iter().find(|known| text == *known) {
            return Failure::Address(reason);
        }

        cause = error.source();
    }

    Failure::Unreachable
}

fn method(name: &str) -> Option<Method> {
    Some(match name {
        "get" => Method::GET,
        "post" => Method::POST,
        "put" => Method::PUT,
        "patch" => Method::PATCH,
        "delete" => Method::DELETE,
        _ => return None,
    })
}

/// An address as others compare it, without a `/` at the end.
fn plain(url: &Url) -> &str {
    url.as_str().trim_end_matches('/')
}

#[cfg(test)]
mod tests {
    use laravel::testing::prelude::*;

    use super::*;

    #[laravel::test(app = crate::testing::create)]
    async fn only_a_few_answers_are_cleaned_at_once(_app: Application) {
        let answer = || {
            clean(
                "It's s3cret-key.".to_owned(),
                Credential::Bearer("s3cret-key".to_owned()),
            )
        };
        let room = CLEANING.acquire_many(2).await.expect("room");
        assert!(
            tokio::time::timeout(Duration::from_millis(500), answer())
                .await
                .is_err()
        );

        drop(room);
        assert_eq!(answer().await.expect("an answer"), "It's [your owner's key].");
    }
}
