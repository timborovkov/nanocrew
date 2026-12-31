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
use super::{Credential, Failure, Returned, Unsent, read_status, shorten};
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
const MAX_CHOICES: usize = 50;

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
    filename: String,
    part_id: Option<String>,
}

#[derive(Deserialize)]
struct Mail {
    payload: Part,
}

/// One part of a mail, as Gmail's API has it. The files are those with a name.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Part {
    part_id: String,
    filename: String,
    body: PartBody,
    parts: Vec<Part>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct PartBody {
    attachment_id: Option<String>,
    size: usize,
    /// All of it, when it's too small for an ID of its own.
    data: String,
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
                "filename": { "type": "string", "description": "The attachment's `filename`, exactly as it was given." },
                "partId": {
                    "type": "string",
                    "description": "The attachment's `partId`. Only needed if several have the same name.",
                },
            },
            "required": ["messageId", "filename"],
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
        let wanted = serde_json::from_value::<Wanted>(Value::Object(arguments.clone())).ok();
        let Some((wanted, mail)) = wanted.and_then(|wanted| {
            let address = self.address(&[&wanted.message_id])?;

            Some((wanted, address))
        }) else {
            return Ok(refuse(
                "Give it the message's ID and the attachment's filename, as get_message has them.".to_owned(),
            ));
        };
        // Waiting for others doesn't count, because nothing was asked yet...
        let _turn = READING.acquire().await.map_err(|_| Failure::Unreachable)?;

        tokio::time::timeout(TIMEOUT, self.fetch(&wanted, mail))
            .await
            .unwrap_or(Err(Failure::TimedOut))
    }

    /// Google doesn't say that the ID its server gives an attachment is the one its API takes, and a model can get a
    /// long one wrong. So the file is looked up in the mail by its name.
    async fn fetch(&self, wanted: &Wanted, mail: Url) -> Result<Returned, Failure> {
        let mail: Mail = match self.ask(mail).await? {
            Some(answer) => serde_json::from_slice(&answer).map_err(|_| Failure::BrokeOff)?,
            None => return Err(Failure::TooLarge),
        };
        let files = mail.payload.files();
        let mut found = files.iter().filter(|file| match &wanted.part_id {
            Some(id) => file.part_id == *id,
            None => file.filename == wanted.filename,
        });
        let (Some(file), None) = (found.next(), found.next()) else {
            return Ok(refuse(choices(&files)));
        };

        Ok(Returned {
            text: String::new(),
            files: vec![SentFile {
                name: safe_name(&file.filename),
                bytes: self.read(&wanted.message_id, &file.body).await?.ok_or(Unsent::TooLarge),
            }],
            failed: false,
        })
    }

    /// What's in it, or nothing if that's too much.
    async fn read(&self, message: &str, body: &PartBody) -> Result<Option<Vec<u8>>, Failure> {
        if body.size > MAX_WRITE_BYTES {
            return Ok(None);
        }

        let Some(id) = &body.attachment_id else {
            return decode(&body.data).map(Some);
        };
        let address = self.address(&[message, "attachments", id]).ok_or(Failure::BrokeOff)?;
        let Some(answer) = self.ask(address).await? else {
            return Ok(None);
        };
        let body: Body = serde_json::from_slice(&answer).map_err(|_| Failure::BrokeOff)?;
        let bytes = decode(&body.data)?;

        Ok((bytes.len() <= MAX_WRITE_BYTES).then_some(bytes))
    }

    /// Where a message is, or something in it.
    fn address(&self, path: &[&str]) -> Option<Url> {
        // An address leaves out the last two, and would lead somewhere else...
        if path
            .iter()
            .any(|id| id.len() > MAX_ID_BYTES || ["", ".", ".."].contains(id))
        {
            return None;
        }

        let mut address = self.api.clone();
        address
            .path_segments_mut()
            .ok()?
            .pop_if_empty()
            .extend(["gmail", "v1", "users", "me", "messages"])
            .extend(path);

        Some(address)
    }

    /// What Google answers, or nothing if that's too much.
    async fn ask(&self, address: Url) -> Result<Option<Vec<u8>>, Failure> {
        let mut request = self.client.get(address);

        if let Some((name, value)) = self.credential.header()? {
            request = request.header(name, value);
        }

        let response = request.send().await.map_err(|_| Failure::Unreachable)?;
        let status = response.status().as_u16();

        if status != 200 {
            return Err(refusal(status, read(response, MAX_ERROR_BYTES).await?.as_deref()));
        }

        read(response, MAX_ANSWER_BYTES).await
    }
}

impl Part {
    fn files(&self) -> Vec<&Self> {
        let mut files = Vec::new();
        let mut left = vec![self];

        while let Some(part) = left.pop() {
            if !part.filename.is_empty() {
                files.push(part);
            }

            left.extend(part.parts.iter().rev());
        }

        files
    }
}

/// Why it can't tell which one is meant, and what there is.
fn choices(files: &[&Part]) -> String {
    if files.is_empty() {
        return "This message has no attachments.".to_owned();
    }

    let names: Vec<_> = files
        .iter()
        .take(MAX_CHOICES)
        .map(|file| format!("- partId {}: {}", shorten(&file.part_id), shorten(&file.filename)))
        .collect();

    format!(
        "It isn't clear which attachment you mean. Use the partId of one of these:\n{}",
        names.join("\n")
    )
}

fn refuse(text: String) -> Returned {
    Returned {
        text,
        files: Vec::new(),
        failed: true,
    }
}

fn decode(data: &str) -> Result<Vec<u8>, Failure> {
    URL_SAFE.decode(data).map_err(|_| Failure::BrokeOff)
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
