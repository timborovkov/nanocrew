use std::time::Duration;

use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use laravel::prelude::*;
use laravel::task;
use tokio::sync::mpsc::{Receiver, Sender, channel};
use tokio::sync::oneshot;
use tokio::time::timeout;

use crate::actions;
use crate::models::{PhoneCall, PhoneCallPolicy, User};
use crate::services::calls::incoming::TO_NANO;
use crate::services::calls::line::{self, FromPhone};
use crate::services::calls::talk::Phone;

/// Twilio sends 20 milliseconds of sound at a time.
const MOST_BYTES: usize = 64 * 1024;
/// How long it gets to say which call this is.
const SAYS_WHO_WITHIN: Duration = Duration::from_secs(10);
const TAKES_WITHIN: Duration = Duration::from_secs(10);
/// How much sound waits while the voice model comes to the phone, which is about 20 seconds.
const MOST_HEARD: usize = 1_000;
const MOST_SAID: usize = 1_000;

#[laravel::input]
#[validate(authorize(PhoneCallPolicy::steer, route))]
pub struct CallMessage {
    #[validate(required, max_length(1000))]
    pub text: String,
}

/// Twilio's line for a call that someone answered. Anyone can open one, and nothing happens on it without
/// the token of a call that's ringing.
pub async fn line(upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>) -> laravel::Result<Response> {
    let Ok(upgrade) = upgrade else {
        return Err(laravel::abort_with(426, "This address is only for phone calls."));
    };

    let (opened, socket) = oneshot::channel();

    // Its own task, because what was said has to be saved after the line is gone too...
    task::spawn(async move {
        if let Ok(socket) = socket.await {
            answer(socket).await;
        }
    });

    Ok(Response::from_http(
        upgrade
            .max_message_size(MOST_BYTES)
            .max_frame_size(MOST_BYTES)
            .on_upgrade(async move |socket| {
                let _ = opened.send(socket);
            }),
    ))
}

async fn answer(mut socket: WebSocket) {
    let opened = timeout(SAYS_WHO_WITHIN, async {
        loop {
            match socket.recv().await {
                Some(Ok(Message::Text(text))) => {
                    if let Some(open @ FromPhone::Open { .. }) = line::read(&text) {
                        return Some(open);
                    }
                }
                Some(Ok(_)) => {}
                Some(Err(_)) | None => return None,
            }
        }
    });
    let Ok(Some(FromPhone::Open {
        stream,
        sid,
        call,
        token,
    })) = opened.await
    else {
        return;
    };
    let (hears, heard) = channel(MOST_HEARD);
    let (says, said) = channel(MOST_SAID);
    task::spawn(pass_on(socket, hears, said));

    let phone = Phone { stream, heard, says };

    let done = if call == TO_NANO {
        actions::incoming_calls::carry(&sid, &token, phone).await
    } else {
        actions::phone_calls::carry(sid, &call, &token, phone).await
    };

    if let Err(error) = done {
        laravel::report(error);
    }
}

/// Carry everything between the line and whoever speaks on it, until either is gone.
async fn pass_on(mut socket: WebSocket, hears: Sender<FromPhone>, mut said: Receiver<String>) {
    loop {
        tokio::select! {
            message = socket.recv() => match message {
                Some(Ok(Message::Text(text))) => match line::read(&text) {
                    Some(FromPhone::Closed) => break,
                    // If nobody listens for that long, some of it is lost...
                    Some(heard) => drop(hears.try_send(heard)),
                    None => {}
                },
                Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                Some(Ok(_)) => {}
            },
            message = said.recv() => {
                let Some(message) = message else { break };

                if !matches!(timeout(TAKES_WITHIN, socket.send(Message::Text(message.into()))).await, Ok(Ok(()))) {
                    break;
                }
            }
        }
    }

    // They may be gone already...
    let _ = timeout(TAKES_WITHIN, socket.send(Message::Close(None))).await;
}

/// Write something to the one on the phone.
pub async fn say(call: PhoneCall, Valid(input): Valid<CallMessage>) -> laravel::Result<Redirect> {
    actions::phone_calls::say(&call, &input.text).await?;

    Ok(Redirect::back())
}

/// Hang up.
pub async fn destroy(Authenticated(user): Authenticated<User>, call: PhoneCall) -> laravel::Result<Redirect> {
    user.authorize(PhoneCallPolicy::steer, &call).await?;

    actions::phone_calls::hang_up(&call).await?;

    Ok(Redirect::back())
}
