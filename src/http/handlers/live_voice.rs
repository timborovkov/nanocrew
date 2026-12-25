use std::time::Duration;

use axum::body::Bytes;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::HeaderMap;
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use laravel::prelude::*;
use laravel::session::Session;
use laravel::task;
use tokio::sync::mpsc::{Receiver, Sender, channel};
use tokio::sync::oneshot;
use tokio::time::{Instant, interval, timeout};

use super::screens::is_from_here;
use crate::actions::devices::Login;
use crate::actions::live_voice;
use crate::models::{Nano, NanoPolicy, User};
use crate::services::voice::live::{FromPage, Page, ToPage, read};

/// A second of sound is 48 KB, and pages send a fraction of that at a time.
const MAX_MESSAGE_BYTES: usize = 64 * 1024;
const PING_EVERY: Duration = Duration::from_secs(20);
/// How long to wait for someone who doesn't answer, like a phone that lost its network.
const GONE_AFTER: Duration = Duration::from_secs(45);
/// How much can wait on its way to the page or from it.
const WAITING: usize = 256;

#[laravel::query]
pub struct Talk {
    /// The model that they've just read their voice goes to.
    pub told: Option<String>,
}

/// Connect a page to the model that speaks for a nano, for as long as someone talks with it.
pub async fn talk(
    Authenticated(user): Authenticated<User>,
    session: Session,
    nano: Nano,
    Query(Talk { told }): Query<Talk>,
    headers: HeaderMap,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> laravel::Result<Response> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    if !is_from_here(&headers) {
        return Err(laravel::abort(403));
    }

    let Ok(upgrade) = upgrade else {
        return Err(laravel::abort_with(426, "This address is only for voice chats."));
    };
    let (opened, socket) = oneshot::channel();
    let login = Login::of(&session);

    task::spawn(async move {
        let Ok(socket) = socket.await else { return };
        let (hears, heard) = channel(WAITING);
        let (says, said) = channel(WAITING);
        let line = task::spawn(pass_on(socket, hears, said));
        let mut page = Page { heard, says };

        if let Err(error) = live_voice::connect(user, login, nano, told.as_deref(), &mut page).await {
            laravel::report(error);

            let problem = Some("Something went wrong on our side, so the voice chat ended.".to_owned());
            let _ = page.says.send(ToPage::End { problem }).await;
        }

        // What's still on its way gets there first...
        drop(page);
        let _ = line.await;
    });

    Ok(Response::from_http(
        upgrade
            .max_message_size(MAX_MESSAGE_BYTES)
            .max_frame_size(MAX_MESSAGE_BYTES)
            .on_upgrade(async move |socket| {
                let _ = opened.send(socket);
            }),
    ))
}

/// Take what comes from the page, and send it what's for it, in order. It's closed once that's all.
async fn pass_on(mut socket: WebSocket, hears: Sender<FromPage>, mut said: Receiver<ToPage>) {
    let mut ping = interval(PING_EVERY);
    let mut last = Instant::now();

    loop {
        let message = tokio::select! {
            received = socket.recv() => {
                last = Instant::now();

                let heard = match received {
                    Some(Ok(Message::Binary(sound))) if sound.len() % 2 == 0 => {
                        FromPage::Sound(BASE64_STANDARD.encode(&sound))
                    }
                    Some(Ok(Message::Text(text))) => match read(&text) {
                        Some(heard) => heard,
                        None => continue,
                    },
                    Some(Ok(Message::Close(_)) | Err(_)) | None => return,
                    Some(Ok(_)) => continue,
                };

                // Waiting for room could hold up what's for the page, which is what makes room...
                let _ = hears.try_send(heard);

                continue;
            }
            next = said.recv() => match next {
                Some(ToPage::Sound(sound)) => match BASE64_STANDARD.decode(sound) {
                    Ok(sound) => Message::Binary(sound.into()),
                    Err(_) => continue,
                },
                Some(other) => match serde_json::to_string(&other) {
                    Ok(text) => Message::text(text),
                    Err(_) => continue,
                },
                None => break,
            },
            // Every browser answers these by itself...
            _ = ping.tick() => {
                if last.elapsed() > GONE_AFTER {
                    return;
                }

                Message::Ping(Bytes::new())
            }
        };

        if !matches!(timeout(GONE_AFTER, socket.send(message)).await, Ok(Ok(()))) {
            return;
        }
    }

    let _ = timeout(GONE_AFTER, socket.send(Message::Close(None))).await;
}
