//! What a command says while it runs: a stream of JSON messages, each with its length in front.
//!
//! See <https://connectrpc.com/docs/protocol/#streaming-rpcs>.

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use futures_util::StreamExt;
use futures_util::stream::BoxStream;
use laravel::http::client::Error;
use serde::Deserialize;
use serde_json::Value;

use super::unavailable;

/// Compression, which wasn't asked for, and the message that ends the stream.
const COMPRESSED: u8 = 1;
const LAST: u8 = 2;
const HEAD_BYTES: usize = 5;
/// Far more than one message should ever be.
const MAX_MESSAGE_BYTES: usize = 32 * 1024 * 1024;

pub enum Event {
    Start,
    Output(Vec<u8>),
    Errors(Vec<u8>),
    /// A command that was stopped has no exit code.
    End {
        code: Option<i32>,
    },
    Nothing,
}

pub struct Frames {
    chunks: BoxStream<'static, Result<Vec<u8>, ()>>,
    waiting: Vec<u8>,
}

#[derive(Deserialize)]
struct Message {
    #[serde(default)]
    event: Said,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Said {
    start: Option<Value>,
    data: Option<Data>,
    end: Option<End>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Data {
    stdout: String,
    stderr: String,
}

/// Zeros are left out.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct End {
    exit_code: i32,
    exited: bool,
}

impl Frames {
    pub fn new<Bytes: AsRef<[u8]>>(
        chunks: impl futures_util::Stream<Item = Result<Bytes, Error>> + Send + 'static,
    ) -> Self {
        Self {
            chunks: chunks
                .map(|chunk| chunk.map(|bytes| bytes.as_ref().to_vec()).map_err(drop))
                .boxed(),
            waiting: Vec::new(),
        }
    }

    /// The next thing it says. A stream that stops before the command does is an error.
    pub async fn next(&mut self) -> laravel::Result<Event> {
        let head = self.take(HEAD_BYTES).await?;
        let length = usize::try_from(u32::from_be_bytes([head[1], head[2], head[3], head[4]])).unwrap_or(usize::MAX);

        if head[0] & COMPRESSED != 0 || length > MAX_MESSAGE_BYTES {
            return Err(unavailable("E2B's answer made no sense"));
        }

        let message = self.take(length).await?;

        if head[0] & LAST != 0 {
            let kind = serde_json::from_slice::<Value>(&message)
                .ok()
                .and_then(|last| last["error"]["code"].as_str().map(str::to_owned));
            tracing::warn!(kind, "a command at E2B was cut off");

            return Err(lost());
        }

        read(&message)
    }

    async fn take(&mut self, length: usize) -> laravel::Result<Vec<u8>> {
        while self.waiting.len() < length {
            match self.chunks.next().await {
                Some(Ok(chunk)) => self.waiting.extend(chunk),
                Some(Err(())) | None => return Err(lost()),
            }
        }

        Ok(self.waiting.drain(..length).collect())
    }
}

pub fn pack(message: &Value) -> Vec<u8> {
    let message = message.to_string().into_bytes();
    let length = u32::try_from(message.len()).expect("a command is much shorter");

    [&[0], length.to_be_bytes().as_slice(), &message].concat()
}

fn read(message: &[u8]) -> laravel::Result<Event> {
    let senseless = || unavailable("E2B's answer made no sense");
    let Message { event } = serde_json::from_slice(message).map_err(|_| senseless())?;

    if let Some(end) = event.end {
        return Ok(Event::End {
            code: end.exited.then_some(end.exit_code),
        });
    }

    Ok(match event.data {
        Some(Data { stdout, .. }) if !stdout.is_empty() => {
            Event::Output(BASE64.decode(stdout).map_err(|_| senseless())?)
        }
        Some(Data { stderr, .. }) => Event::Errors(BASE64.decode(stderr).map_err(|_| senseless())?),
        None if event.start.is_some() => Event::Start,
        None => Event::Nothing,
    })
}

fn lost() -> laravel::Error {
    unavailable("lost the connection to it")
}
