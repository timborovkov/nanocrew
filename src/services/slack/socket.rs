//! The line that Slack sends messages on. This server opens it, so it needs no public address.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use laravel::http::client::reqwest::header::{
    CONNECTION, SEC_WEBSOCKET_ACCEPT, SEC_WEBSOCKET_KEY, SEC_WEBSOCKET_VERSION, UPGRADE,
};
use laravel::http::client::reqwest::redirect::Policy;
use laravel::http::client::reqwest::{self, Client, StatusCode, Url};
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::time::timeout;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::handshake::client::generate_key;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::{Role, WebSocketConfig};
use tokio_tungstenite::tungstenite::{Bytes, Message};

const CONNECT_FOR: Duration = Duration::from_secs(20);

/// How long it may be quiet before asking whether anyone is still there, and how long to wait for that.
const QUIET: Duration = Duration::from_secs(45);

const MOST_BYTES: usize = 4 * 1024 * 1024;

/// Something that came in on the line.
#[derive(Debug, PartialEq)]
pub enum News {
    /// It works.
    Open,
    /// Something happened. Slack wants to hear that it arrived.
    Event { receipt: String, payload: Value },
    /// Slack is about to close it, and wants a new one opened.
    Closing,
    /// The app doesn't use lines any more.
    TurnedOff,
}

pub struct Line<S = reqwest::Upgraded> {
    stream: WebSocketStream<S>,
}

/// Whether this is a place of Slack's.
pub fn is_slacks(address: &Url) -> bool {
    address.scheme() == "wss"
        && address.port().is_none()
        && address.host_str().is_some_and(|host| host.ends_with(".slack.com"))
}

/// Open the line. It goes the same way as every other request, so proxies and certificates work as they do
/// there.
pub async fn open(address: &Url) -> Option<Line> {
    let address = address.as_str().strip_prefix("wss://")?;
    let key = generate_key();
    let client = Client::builder().http1_only().redirect(Policy::none()).build().ok()?;
    let request = client
        .get(format!("https://{address}"))
        .header(CONNECTION, "Upgrade")
        .header(UPGRADE, "websocket")
        .header(SEC_WEBSOCKET_VERSION, "13")
        .header(SEC_WEBSOCKET_KEY, &key);

    let opened = timeout(CONNECT_FOR, async {
        let response = request.send().await.ok()?;
        let accepted = response.headers().get(SEC_WEBSOCKET_ACCEPT)?.to_str().ok()?;

        if response.status() != StatusCode::SWITCHING_PROTOCOLS || accepted != derive_accept_key(key.as_bytes()) {
            return None;
        }

        response.upgrade().await.ok()
    });

    Some(Line::over(opened.await.ok()??).await)
}

impl<S: AsyncRead + AsyncWrite + Unpin> Line<S> {
    /// For a test, over anything that both ends can read and write.
    pub async fn over(stream: S) -> Self {
        let limits = WebSocketConfig::default()
            .max_message_size(Some(MOST_BYTES))
            .max_frame_size(Some(MOST_BYTES));

        Self {
            stream: WebSocketStream::from_raw_socket(stream, Role::Client, Some(limits)).await,
        }
    }

    /// The next thing that comes in, or nothing once the line is dead.
    pub async fn next(&mut self) -> Option<News> {
        let mut asked = false;

        loop {
            let Ok(message) = timeout(QUIET, self.stream.next()).await else {
                if asked {
                    return None;
                }

                asked = true;
                self.stream.send(Message::Ping(Bytes::new())).await.ok()?;
                continue;
            };

            asked = false;

            match message?.ok()? {
                Message::Text(text) => {
                    if let Some(news) = read(&text) {
                        return Some(news);
                    }
                }
                Message::Close(_) => return None,
                _ => {}
            }
        }
    }

    /// Say that something arrived, or Slack sends it again.
    pub async fn confirm(&mut self, receipt: &str) -> Option<()> {
        let answer = json!({ "envelope_id": receipt }).to_string();

        self.stream.send(Message::text(answer)).await.ok()
    }
}

fn read(text: &str) -> Option<News> {
    let mut sent: Value = serde_json::from_str(text).ok()?;

    match sent["type"].as_str()? {
        "hello" => Some(News::Open),
        "disconnect" if sent["reason"] == "link_disabled" => Some(News::TurnedOff),
        "disconnect" => Some(News::Closing),
        _ => Some(News::Event {
            receipt: sent["envelope_id"].as_str()?.to_owned(),
            payload: sent["payload"].take(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_only_goes_to_slack() {
        let is_ok = |address: &str| Url::parse(address).is_ok_and(|address| is_slacks(&address));

        assert!(is_ok("wss://wss-primary.slack.com/link/?ticket=x&app_id=A1"));

        for elsewhere in [
            "ws://wss-primary.slack.com/link",
            "wss://slack.com.example.com/link",
            "wss://evilslack.com/link",
            "wss://wss-primary.slack.com:99/link",
        ] {
            assert!(!is_ok(elsewhere), "{elsewhere}");
        }
    }

    #[test]
    fn it_reads_what_slack_sends() {
        assert_eq!(read(r#"{"type":"hello","num_connections":1}"#), Some(News::Open));
        assert_eq!(read(r#"{"type":"disconnect","reason":"warning"}"#), Some(News::Closing));
        assert_eq!(
            read(r#"{"type":"disconnect","reason":"link_disabled"}"#),
            Some(News::TurnedOff)
        );
        assert_eq!(
            read(r#"{"type":"events_api","envelope_id":"e1","payload":{"a":1}}"#),
            Some(News::Event {
                receipt: "e1".to_owned(),
                payload: json!({ "a": 1 }),
            })
        );
        assert_eq!(read("nonsense"), None);
    }
}
