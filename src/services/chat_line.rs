//! The line that some chat apps send messages on. This server opens it, so it needs no public address.

use std::time::Duration;

use laravel::http::client::reqwest::header::{
    CONNECTION, SEC_WEBSOCKET_ACCEPT, SEC_WEBSOCKET_KEY, SEC_WEBSOCKET_VERSION, UPGRADE,
};
use laravel::http::client::reqwest::redirect::Policy;
use laravel::http::client::reqwest::{Client, StatusCode, Upgraded, Url};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::time::timeout;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::handshake::client::generate_key;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::{Role, WebSocketConfig};

use crate::models::ChatApp;
use crate::services::chat_apps::{Incoming, Refusal};

const CONNECT_FOR: Duration = Duration::from_secs(20);

/// The largest thing that may come in on a line.
pub const MOST_BYTES: usize = 4 * 1024 * 1024;

/// Something that came in on a line.
#[derive(Debug, PartialEq)]
pub enum News {
    /// It works.
    Open,
    /// Something happened. The other side wants to hear that it arrived.
    Event { receipt: String, payload: Value },
    /// It's about to be closed, and the other side wants a new one opened.
    Closing,
    /// The app doesn't use lines any more.
    TurnedOff,
}

/// An open line.
pub trait Line: Send {
    /// The next thing that comes in, or nothing once the line is dead.
    fn next(&mut self) -> impl Future<Output = Option<News>> + Send;

    /// Say that what came in last arrived, or it's sent again. Returns nothing if nobody hears that any more.
    fn confirm(&mut self, receipt: &str) -> impl Future<Output = Option<()>> + Send;
}

/// An app that has such a line.
pub trait Caller: Send + Sync {
    type Line: Line + 'static;

    /// Open one, or say why the app won't.
    fn open(&self) -> impl Future<Output = Result<Self::Line, Refusal>> + Send;

    /// Read a message from what came in, if someone from there wrote it to the bot.
    fn read(app: &ChatApp, payload: &Value) -> Option<Incoming>;

    /// What was written in a chat since then, the oldest first. The time is either a message's or in seconds.
    fn since(&self, chat: &str, moment: &str) -> impl Future<Output = Result<Vec<Incoming>, Refusal>> + Send;
}

/// Open a connection for a line. It goes the same way as every other request, so proxies and certificates
/// work as they do there. The address has a key in it, so it's never logged.
pub async fn connect(address: &Url) -> Option<Upgraded> {
    connect_with(address, None).await
}

/// `connect`, with a key that goes in a header.
pub async fn connect_with(address: &Url, bearer: Option<&str>) -> Option<Upgraded> {
    let address = address.as_str().strip_prefix("wss://")?;
    let key = generate_key();
    let client = Client::builder().http1_only().redirect(Policy::none()).build().ok()?;
    let mut request = client
        .get(format!("https://{address}"))
        .header(CONNECTION, "Upgrade")
        .header(UPGRADE, "websocket")
        .header(SEC_WEBSOCKET_VERSION, "13")
        .header(SEC_WEBSOCKET_KEY, &key);

    if let Some(bearer) = bearer {
        request = request.bearer_auth(bearer);
    }

    let opened = timeout(CONNECT_FOR, async {
        let response = request.send().await.ok()?;
        let accepted = response.headers().get(SEC_WEBSOCKET_ACCEPT)?.to_str().ok()?;

        if response.status() != StatusCode::SWITCHING_PROTOCOLS || accepted != derive_accept_key(key.as_bytes()) {
            return None;
        }

        response.upgrade().await.ok()
    });

    opened.await.ok()?
}

/// Our end of a connection.
pub async fn over<S: AsyncRead + AsyncWrite + Unpin>(stream: S) -> WebSocketStream<S> {
    let limits = WebSocketConfig::default()
        .max_message_size(Some(MOST_BYTES))
        .max_frame_size(Some(MOST_BYTES));

    WebSocketStream::from_raw_socket(stream, Role::Client, Some(limits)).await
}
