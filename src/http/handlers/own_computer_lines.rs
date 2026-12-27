use std::time::Duration;

use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use laravel::prelude::*;
use laravel::task;
use tokio::sync::Semaphore;
use tokio::sync::mpsc::{Receiver, Sender, channel};
use tokio::time::timeout;

use crate::actions::own_computers::{self, Wire};

/// Without the `/api` that every route there gets.
pub const ROUTE: &str = "/own-computers/line";

/// More than the longest part of a message.
const MOST_BYTES: usize = 128 * 1024;
const MOST_WAITING: usize = 32;
const TAKES_WITHIN: Duration = Duration::from_secs(10);

/// How many lines there can be. Anyone can open one, and has ten seconds to show who they are.
static ROOM: Semaphore = Semaphore::const_new(500);

/// The line of someone's own computer. The program there opens it, and shows who it is on the line itself.
pub async fn show(upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>) -> laravel::Result<Response> {
    let Ok(upgrade) = upgrade else {
        return Err(laravel::abort_with(426, "This address is only for nanocrew-link."));
    };
    let Ok(place) = ROOM.try_acquire() else {
        return Err(laravel::abort(503));
    };

    let (hears, heard) = channel(MOST_WAITING);
    let (says, said) = channel(MOST_WAITING);

    // Its own task, because it still saves something once the line is gone. It begins here, because what comes after the
    // upgrade is outside the application. Without an upgrade nobody holds `hears`, which ends it...
    task::spawn(async move {
        if let Err(error) = own_computers::carry(Wire::new(heard, says)).await {
            laravel::report(error);
        }

        drop(place);
    });

    Ok(Response::from_http(
        upgrade
            .max_message_size(MOST_BYTES)
            .max_frame_size(MOST_BYTES)
            .on_upgrade(async move |socket| pass_on(socket, hears, said).await),
    ))
}

/// Carry everything between the line and whoever speaks on it, until either is gone.
async fn pass_on(mut socket: WebSocket, hears: Sender<Vec<u8>>, mut said: Receiver<Vec<u8>>) {
    loop {
        tokio::select! {
            message = socket.recv() => match message {
                Some(Ok(Message::Binary(part))) => {
                    if hears.send(part.to_vec()).await.is_err() {
                        break;
                    }
                }
                Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
                _ => break,
            },
            part = said.recv() => {
                let Some(part) = part else { break };
                let sent = timeout(TAKES_WITHIN, socket.send(Message::Binary(part.into()))).await;

                if !matches!(sent, Ok(Ok(()))) {
                    break;
                }
            }
        }
    }

    // They may be gone already...
    let _ = timeout(TAKES_WITHIN, socket.send(Message::Close(None))).await;
}
