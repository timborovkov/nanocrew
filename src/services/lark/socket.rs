//! The line that Lark sends messages on. Lark only describes it through its own libraries, so this does what
//! those do.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use laravel::http::client::reqwest;
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::time::{Instant, timeout_at};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;

use super::frame::{CONTROL, DATA, Frame};
use crate::services::chat_line::{self, MOST_BYTES, News};

/// What says that an event arrived.
const ARRIVED: &str = r#"{"code":200,"headers":null,"data":null}"#;

/// How long to wait for the rest of an event that comes in parts, and how many there can be.
const PARTS_WITHIN: Duration = Duration::from_secs(5);
const MOST_PARTS: usize = 64;

pub struct Line<S = reqwest::Upgraded> {
    stream: WebSocketStream<S>,
    /// Who we are on this line, as Lark numbers it.
    service: i32,
    /// How often Lark wants to hear from us. It says something back each time.
    every: Duration,
    next_ping: Instant,
    dead_at: Instant,
    greeted: bool,
    /// Events of which not everything came yet.
    parts: Vec<Parts>,
    /// The one to say has arrived.
    last: Option<Frame>,
}

struct Parts {
    message: String,
    since: Instant,
    held: Vec<Option<Vec<u8>>>,
}

impl<S: AsyncRead + AsyncWrite + Unpin> Line<S> {
    pub async fn over(stream: S, service: i32, every: Duration) -> Self {
        let now = Instant::now();

        Self {
            stream: chat_line::over(stream).await,
            service,
            every,
            next_ping: now,
            dead_at: now + patience(every),
            greeted: false,
            parts: Vec::new(),
            last: None,
        }
    }

    async fn send(&mut self, frame: &Frame) -> Option<()> {
        self.stream.send(Message::binary(frame.write())).await.ok()
    }

    /// The whole payload that a frame completes, if it does.
    fn complete(&mut self, frame: &Frame) -> Option<Vec<u8>> {
        let number = |name| frame.header(name).parse::<usize>().unwrap_or(0);
        let (sum, seq) = (number("sum"), number("seq"));

        if sum <= 1 {
            return Some(frame.payload.clone());
        }

        let now = Instant::now();
        self.parts
            .retain(|parts| now.duration_since(parts.since) < PARTS_WITHIN);

        if sum > MOST_PARTS || seq >= sum {
            return None;
        }

        let message = frame.header("message_id");
        let at = self
            .parts
            .iter()
            .position(|parts| parts.message == message && parts.held.len() == sum)
            .unwrap_or_else(|| {
                self.parts.push(Parts {
                    message: message.to_owned(),
                    since: now,
                    held: vec![None; sum],
                });
                self.parts.len() - 1
            });
        self.parts[at].held[seq] = Some(frame.payload.clone());

        if self.parts[at].held.iter().all(Option::is_some) {
            return Some(
                self.parts
                    .swap_remove(at)
                    .held
                    .into_iter()
                    .flatten()
                    .flatten()
                    .collect(),
            );
        }

        // Nobody writes this much, and it would all be kept...
        let held: usize = self
            .parts
            .iter()
            .flat_map(|parts| parts.held.iter().flatten())
            .map(Vec::len)
            .sum();

        if held > MOST_BYTES {
            self.parts.clear();
        }

        None
    }
}

/// How long it may be quiet before nobody is there any more.
fn patience(every: Duration) -> Duration {
    every * 2 + Duration::from_secs(5)
}

impl<S: AsyncRead + AsyncWrite + Unpin + Send> chat_line::Line for Line<S> {
    async fn next(&mut self) -> Option<News> {
        // Nothing says so, but it wouldn't be open otherwise...
        if !self.greeted {
            self.greeted = true;

            return Some(News::Open);
        }

        loop {
            let now = Instant::now();

            if now >= self.dead_at {
                return None;
            }

            if now >= self.next_ping {
                self.next_ping = now + self.every;
                self.send(&Frame {
                    service: self.service,
                    method: CONTROL,
                    headers: vec![("type".to_owned(), "ping".to_owned())],
                    ..Frame::default()
                })
                .await?;
            }

            let Ok(message) = timeout_at(self.next_ping.min(self.dead_at), self.stream.next()).await else {
                continue;
            };
            let message = message?.ok()?;
            self.dead_at = Instant::now() + patience(self.every);

            let frame = match message {
                Message::Binary(bytes) => Frame::read(&bytes),
                Message::Close(_) => return None,
                _ => None,
            };
            let Some(frame) = frame.filter(|frame| frame.method == DATA && frame.header("type") == "event") else {
                continue;
            };

            if let Some(payload) = self.complete(&frame) {
                let receipt = frame.header("message_id").to_owned();
                self.last = Some(frame);

                return Some(News::Event {
                    receipt,
                    payload: serde_json::from_slice(&payload).unwrap_or(Value::Null),
                });
            }
        }
    }

    async fn confirm(&mut self, receipt: &str) -> Option<()> {
        // It wants its own words back, with how that went...
        let Some(mut frame) = self.last.take().filter(|frame| frame.header("message_id") == receipt) else {
            return Some(());
        };

        frame.headers.push(("biz_rt".to_owned(), "1".to_owned()));
        frame.payload = ARRIVED.as_bytes().to_vec();
        self.send(&frame).await
    }
}
