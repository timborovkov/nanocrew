//! The attachments of a connected Gmail account. Google's server only says what a mail has with it, and has no tool
//! that returns the file. So its connection gets one of ours, which asks Gmail's own API with the same sign-in.

use std::borrow::Cow;
use std::time::Duration;

use base64::engine::Engine;
use laravel::container::singleton;
use laravel::http::client::reqwest::{Client, Response, Url};
use rmcp::model::{JsonObject, Tool};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::Semaphore;

use super::schemas::{self, Offered};
use super::sent_files::{SentFile, URL_SAFE};
use super::{Credential, Failure, Returned, read_status, shorten};
use crate::actions::uploads::safe_name;
use crate::services::addresses::Address;
use crate::services::apps;
use crate::services::sandbox::MAX_WRITE_BYTES;

/// Unlike any name Google uses. If its server gets one like it, that one counts.
pub const TOOL: &str = "save_attachment";

const TIMEOUT: Duration = Duration::from_secs(120);

/// The largest file in Base64, and what's around it.
const MAX_ANSWER_BYTES: usize = MAX_WRITE_BYTES / 3 * 4 + 4096;
const MAX_ERROR_BYTES: usize = 64 * 1024;
const MAX_ID_BYTES: usize = 2048;

/// What a sign-in has to allow for it. Everyone is asked for that when they connect Gmail.
const SCOPE: &str = "https://www.googleapis.com/auth/gmail.readonly";

/// How many may be read at once, because each takes up to a hundred megabytes of memory meanwhile.
static READING: Semaphore = Semaphore::const_new(2);

/// Where Gmail is.
pub struct Gmail {
    /// Google's MCP server for it. No other server's connection gets the tool.
    pub server: String,
    /// The API of the same company, and the only other place its sign-in goes.
    pub api: String,
}

#[singleton]
async fn gmail() -> laravel::Result<Gmail> {
    let app = apps::APPS.iter().find(|app| app.id == "gmail");

    Ok(Gmail {
        server: app.map(|app| app.address.to_owned()).unwrap_or_default(),
        api: "https://gmail.googleapis.com".to_owned(),
    })
}

/// A way to one account's attachments.
pub struct Attachments {
    api: Url,
    client: Client,
    credential: Credential,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Wanted {
    message_id: String,
    attachment_id: String,
    filename: String,
}

#[derive(Deserialize)]
struct Body<'a> {
    #[serde(borrow, default)]
    data: Cow<'a, str>,
}

pub fn tool() -> Offered {
    let described = json!({
        "name": TOOL,
        "description": "Save a file that's attached to a message, such as an invoice, on the nano's computer. The \
                        answer says where it is. get_message and get_thread say which attachments a message has. One \
                        can have up to 25 MB.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "messageId": { "type": "string", "description": "The ID of the message." },
                "attachmentId": { "type": "string", "description": "The attachment's `id`, exactly as it was given." },
                "filename": { "type": "string", "description": "The attachment's `filename`." },
            },
            "required": ["messageId", "attachmentId", "filename"],
        },
        "annotations": { "readOnlyHint": true },
    });
    let described: Tool = serde_json::from_value(described).expect("a tool");

    schemas::read(vec![described]).remove(0)
}

impl Attachments {
    pub fn new(api: &Address, credential: Credential) -> Result<Self, Failure> {
        Ok(Self {
            api: Url::parse(&api.url).map_err(|_| Failure::Unreachable)?,
            client: api.transport().map_err(|_| Failure::Unreachable)?,
            credential,
        })
    }

    pub(super) async fn get(&self, arguments: &JsonObject) -> Result<Returned, Failure> {
        let Some((address, name)) = self.find(arguments) else {
            return Ok(Returned {
                text: "Give it the message's ID, and the attachment's ID and filename, as get_message has them."
                    .to_owned(),
                files: Vec::new(),
                failed: true,
            });
        };
        // Waiting for others doesn't count, because nothing was asked yet...
        let _turn = READING.acquire().await.map_err(|_| Failure::Unreachable)?;
        let bytes = tokio::time::timeout(TIMEOUT, self.fetch(address))
            .await
            .unwrap_or(Err(Failure::TimedOut))?;

        Ok(Returned {
            text: String::new(),
            files: vec![SentFile { name, bytes }],
            failed: false,
        })
    }

    /// Where the attachment is, and what to call it.
    fn find(&self, arguments: &JsonObject) -> Option<(Url, String)> {
        let wanted: Wanted = serde_json::from_value(Value::Object(arguments.clone())).ok()?;
        let ids = [&wanted.message_id, &wanted.attachment_id];

        // An address leaves out the last two, and would lead somewhere else...
        if ids
            .iter()
            .any(|id| id.len() > MAX_ID_BYTES || ["", ".", ".."].contains(&id.as_str()))
        {
            return None;
        }

        let mut address = self.api.clone();
        address.path_segments_mut().ok()?.pop_if_empty().extend([
            "gmail",
            "v1",
            "users",
            "me",
            "messages",
            &wanted.message_id,
            "attachments",
            &wanted.attachment_id,
        ]);

        Some((address, safe_name(&wanted.filename)))
    }

    /// What's in it, or nothing if that's too much.
    async fn fetch(&self, address: Url) -> Result<Option<Vec<u8>>, Failure> {
        let mut request = self.client.get(address);

        if let Some((name, value)) = self.credential.header()? {
            request = request.header(name, value);
        }

        let response = request.send().await.map_err(|_| Failure::Unreachable)?;
        let status = response.status().as_u16();

        if status != 200 {
            return Err(refusal(status, read(response, MAX_ERROR_BYTES).await?.as_deref()));
        }

        let Some(answer) = read(response, MAX_ANSWER_BYTES).await? else {
            return Ok(None);
        };
        let body: Body = serde_json::from_slice(&answer).map_err(|_| Failure::BrokeOff)?;
        let bytes = URL_SAFE.decode(body.data.as_bytes()).map_err(|_| Failure::BrokeOff)?;

        Ok((bytes.len() <= MAX_WRITE_BYTES).then_some(bytes))
    }
}

/// Why Google didn't give it. Its own words say what to do, such as turning its API on.
fn refusal(status: u16, answer: Option<&[u8]>) -> Failure {
    let answer: Value = answer
        .and_then(|answer| serde_json::from_slice(answer).ok())
        .unwrap_or_default();
    let error = &answer["error"];

    match (status, error["message"].as_str()) {
        (401, _) => Failure::NeedsSignIn,
        (403, _) if error["errors"][0]["reason"] == "insufficientPermissions" => {
            Failure::NeedsMore(Some(SCOPE.to_owned()))
        }
        (400 | 403 | 404, Some(message)) => Failure::Refused(shorten(message)),
        _ => read_status(status),
    }
}

/// All of an answer, or nothing if it's more than that.
async fn read(mut response: Response, limit: usize) -> Result<Option<Vec<u8>>, Failure> {
    let mut body = Vec::new();

    while let Some(chunk) = response.chunk().await.map_err(|_| Failure::BrokeOff)? {
        if body.len() + chunk.len() > limit {
            return Ok(None);
        }

        body.extend_from_slice(&chunk);
    }

    Ok(Some(body))
}
