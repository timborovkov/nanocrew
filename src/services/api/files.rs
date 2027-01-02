//! Files in calls to the APIs that come with Nanocrew, where the usual way would miss them.

use std::borrow::Cow;
use std::time::Duration;

use axum::body::Bytes;
use laravel::http::client::reqwest::Response;
use laravel::http::client::reqwest::header::LOCATION;
use serde::Deserialize;

use super::request::{FileIn, Prepared};
use super::{Api, MAX_FILE_BYTES, READING, read_body, refuse};
use crate::services::mcp::{Failure, Returned, SentFile, Unsent};
use crate::services::public_web::{self, Download, Wanted};

const TIMEOUT: Duration = Duration::from_secs(180);

/// The largest file in Base64, and what's around it.
const MAX_ENCODED_BYTES: usize = MAX_FILE_BYTES / 3 * 4 + 64 * 1024;

/// An attachment as Microsoft has it. Only a file has anything in it.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Attachment<'a> {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    content_type: Option<String>,
    #[serde(borrow, default)]
    content_bytes: Option<Cow<'a, str>>,
}

impl Api {
    /// Never holds a place in `READING` while `take` may want one too, or a few at once would wait for each other.
    pub(super) async fn call_with_file(
        &self,
        way: FileIn,
        mut prepared: Prepared,
        file: Option<Bytes>,
    ) -> Result<Returned, Failure> {
        let called = async {
            match way {
                FileIn::Answer => self.unwrap(self.ask(prepared).await?).await,
                FileIn::Link => self.follow(self.ask(prepared).await?).await,
                FileIn::Request => {
                    let Some(file) = file else {
                        return Ok(refuse("There was no file to send, so nothing was done."));
                    };
                    prepared.body = Some(("application/octet-stream", file));
                    let response = {
                        let _turn = READING.acquire().await.map_err(|_| Failure::Unreachable)?;

                        self.ask(prepared).await?
                    };

                    self.take(response).await
                }
            }
        };

        tokio::time::timeout(TIMEOUT, called)
            .await
            .unwrap_or(Err(Failure::TimedOut))
    }

    async fn unwrap(&self, response: Response) -> Result<Returned, Failure> {
        if !response.status().is_success() {
            return self.take(response).await;
        }

        let _turn = READING.acquire().await.map_err(|_| Failure::BrokeOff)?;
        let body = match read_body(response, MAX_ENCODED_BYTES).await {
            // Its name was in there too...
            Err(Failure::TooLarge) => return Ok(refuse(Unsent::TooLarge.why())),
            body => body?,
        };
        let attachment: Attachment = serde_json::from_slice(&body).map_err(|_| Failure::BrokeOff)?;
        let Some(data) = attachment.content_bytes else {
            return Ok(refuse(
                "That isn't a file. It's another mail or an event, or a link to something online, and Nanocrew can't \
                 save those.",
            ));
        };
        let file = SentFile::read(
            attachment.name.as_deref().unwrap_or("file"),
            attachment.content_type.as_deref().unwrap_or_default(),
            &data,
        )
        .ok_or(Failure::BrokeOff)?;

        Ok(Returned {
            text: String::new(),
            files: vec![SentFile {
                bytes: file.bytes.and_then(|bytes| {
                    if bytes.len() > MAX_FILE_BYTES {
                        Err(Unsent::TooLarge)
                    } else {
                        Ok(bytes)
                    }
                }),
                ..file
            }],
            failed: false,
        })
    }

    /// Get the file where the answer leads to. The key stays here, because that's another server, and the address
    /// itself lets in whoever has it. So it isn't repeated anywhere.
    async fn follow(&self, response: Response) -> Result<Returned, Failure> {
        let location = response.status().is_redirection().then(|| {
            let location = response.headers().get(LOCATION)?;

            location.to_str().ok().map(str::to_owned)
        });
        let Some(Some(location)) = location else {
            return self.take(response).await;
        };
        let _turn = READING.acquire().await.map_err(|_| Failure::BrokeOff)?;
        let wanted = Wanted {
            accept: "*/*",
            user_agent: None,
            limit: |_| (MAX_FILE_BYTES, Unsent::TooLarge.why()),
        };
        let (download, problem) = match public_web::download(&location, &wanted, |_| None).await {
            Ok(download) => (download, None),
            Err(public_web::Failure::TooLarge { start, .. }) => (*start, Some(Unsent::TooLarge)),
            Err(public_web::Failure::Status(status)) => {
                return Ok(refuse(format!(
                    "The file couldn't be downloaded (error {status}). Try again."
                )));
            }
            Err(_) => return Ok(refuse("The file couldn't be downloaded. Try again.")),
        };
        let Download {
            media_type,
            disposition,
            bytes,
            ..
        } = download;

        self.keep(
            disposition,
            media_type.unwrap_or_default(),
            problem.map_or(Ok(bytes), Err),
        )
        .await
    }
}
