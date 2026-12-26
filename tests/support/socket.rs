//! A real WebSocket, with the bytes a browser would send.

use app::http::handlers::screens::limited;
use axum::Router;
use axum::extract::ws::{WebSocket, WebSocketUpgrade};
use axum::routing::any;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

pub const BINARY: u8 = 2;

/// Our end of a real WebSocket, and the page's.
pub async fn connection(control: bool) -> (WebSocket, TcpStream) {
    let (opened, mut sockets) = tokio::sync::mpsc::channel(1);
    let router = Router::new().route(
        "/",
        any(async move |upgrade: WebSocketUpgrade| {
            limited(upgrade, control).on_upgrade(async move |socket| {
                let _ = opened.send(socket).await;
            })
        }),
    );
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
    let mut page = TcpStream::connect(listener.local_addr().expect("an address"))
        .await
        .expect("a connection");
    tokio::spawn(async move { axum::serve(listener, router).await });

    page.write_all(
        b"GET / HTTP/1.1\r\nHost: localhost\r\nConnection: Upgrade\r\nUpgrade: websocket\r\n\
        Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n",
    )
    .await
    .expect("a request");
    let mut answer = Vec::new();

    while !answer.ends_with(b"\r\n\r\n") {
        answer.push(page.read_u8().await.expect("an answer"));
    }

    assert!(answer.starts_with(b"HTTP/1.1 101"));

    (sockets.recv().await.expect("a socket"), page)
}

/// A message from a browser. The mask that each one needs is zeros here, which changes nothing.
pub fn framed(kind: u8, bytes: &[u8]) -> Vec<u8> {
    let [high, low] = u16::try_from(bytes.len()).expect("not too long").to_be_bytes();

    [&[0x80 | kind, 0x80 | 126, high, low, 0, 0, 0, 0], bytes].concat()
}
