//! Uses the APIs that OpenAPI descriptions tell about, with each operation as a tool. A description is
//! a stranger's words and an answer is outside content, as with an MCP server.
//!
//! The address its owner confirmed is the only place a key ever goes. A description is read without it.

pub mod description;
mod document;
mod request;
mod secrets;
mod shapes;
mod steps;

use std::time::Duration;

use laravel::http::client::reqwest::header::{ACCEPT, CONTENT_TYPE, USER_AGENT};
use laravel::http::client::reqwest::{Client, Method, Response, Url};
use laravel::task;
use serde_json::{Map, Value};
use tokio::sync::Semaphore;

pub use request::Operation;
use secrets::without_secret;

use crate::services::addresses::{Address, NEEDS_HTTPS, NOT_YOURS};
use crate::services::mcp::{Credential, Failure, Returned, cut};

const READ_TIMEOUT: Duration = Duration::from_secs(30);
const CALL_TIMEOUT: Duration = Duration::from_secs(90);

/// One of the biggest that people use, for Stripe, is just over eight megabytes.
const MAX_DESCRIPTION_BYTES: usize = 10 * 1024 * 1024;
const MAX_ANSWER_BYTES: usize = 4 * 1024 * 1024;

/// How many answers may be cleaned at once. One that's full of keys takes a lot of memory.
static CLEANING: Semaphore = Semaphore::const_new(2);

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

    pub async fn call(&self, operation: &Operation, inputs: &Map<String, Value>) -> Result<Returned, Failure> {
        let prepared = match operation.prepare(&self.address.url, inputs) {
            Ok(prepared) => prepared,
            Err(reason) => {
                return Ok(Returned {
                    text: reason,
                    files: Vec::new(),
                    failed: true,
                });
            }
        };

        tokio::time::timeout(CALL_TIMEOUT, self.send(prepared))
            .await
            .unwrap_or(Err(Failure::TimedOut))
    }

    async fn send(&self, prepared: request::Prepared) -> Result<Returned, Failure> {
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
        let status = response.status().as_u16();

        if status == 401 && !matches!(self.credential, Credential::None) {
            return Err(Failure::NeedsSignIn);
        }

        let kind = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|kind| kind.to_str().ok())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let body = read_body(response, MAX_ANSWER_BYTES).await?;

        self.read(status, &kind, body).await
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

/// Take the key out of an answer, and what's too much of it.
async fn clean(text: String, credential: Credential) -> laravel::Result<String> {
    let room = CLEANING.acquire().await?;

    // A few megabytes take a while, and would hold up others. Nothing stops this once it has started,
    // so it keeps its place even if whoever asked is gone...
    Ok(task::spawn_blocking(move || {
        let _room = room;

        cut(&without_secret(text, &credential))
    })
    .await?)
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
