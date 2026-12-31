use std::time::Duration;

use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use laravel::prelude::*;
use laravel::task;
use tokio::sync::mpsc::{Receiver, Sender, channel};
use tokio::sync::oneshot;
use tokio::time::{Instant, sleep_until, timeout};

use crate::actions;
use crate::actions::call_settings;
use crate::models::{PhoneCall, PhoneCallPolicy, User};
use crate::services::calls::Api;
use crate::services::calls::incoming::TO_NANO;
use crate::services::calls::line::{FromPhone, Opened, ToPhone, Wire};
use crate::services::calls::live::Openings;
use crate::services::calls::talk::Phone;
use crate::services::strangers::{self, Stranger, Strangers};

/// Anyone can open a line, and has ten seconds to say which call it's for.
static STRANGERS: Strangers = Strangers::new();
/// They send 20 milliseconds of sound at a time.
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

/// What a line's address says about it. Twilio says all of that on the line itself.
#[laravel::query]
pub struct OnTheLine {
    /// For Telnyx, which call it is.
    #[default]
    pub call: String,
    #[default]
    pub token: String,
    /// For 46elks, that it's really 46elks.
    #[default]
    pub key: String,
}

/// The phone company's line for a call that someone answered. Anyone can open one, and nothing happens on it without
/// the token of a call that's ringing.
pub async fn line(
    Query(about): Query<OnTheLine>,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
    request: Request,
) -> laravel::Result<Response> {
    let Ok(upgrade) = upgrade else {
        return Err(laravel::abort_with(426, "This address is only for phone calls."));
    };
    let wire = if !about.key.is_empty() {
        let api = call_settings::saved().await?.and_then(|setting| setting.open());

        match api {
            Some(Api::Elks(line)) if line.knows(&about.key) => Wire::elks(),
            _ => return Err(laravel::abort(403)),
        }
    } else if !about.token.is_empty() {
        Wire::telnyx(about.call, about.token)
    } else {
        Wire::twilio()
    };

    let Some(stranger) = STRANGERS.let_in(strangers::visitor(&request)) else {
        return Err(laravel::abort(503));
    };
    let (opened, socket) = oneshot::channel();

    // Its own task, because what was said has to be saved after the line is gone too...
    task::spawn(async move {
        if let Ok(socket) = socket.await {
            answer(socket, wire, stranger).await;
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

async fn answer(mut socket: WebSocket, mut wire: Wire, mut stranger: Stranger) {
    let opened = timeout(SAYS_WHO_WITHIN, async {
        loop {
            match socket.recv().await {
                Some(Ok(Message::Text(text))) => {
                    if let Some(FromPhone::Open(opened)) = wire.read(&text) {
                        return Some(opened);
                    }
                }
                Some(Ok(_)) => {}
                Some(Err(_)) | None => return None,
            }
        }
    });
    let Some(Ok(Some(opened))) = stranger.hear(opened).await else {
        return;
    };
    // If it's for no call after all, it's closed at once...
    drop(stranger);

    if let Err(error) = begin(socket, wire, opened).await {
        laravel::report(error);
    }
}

/// Find out which call this is, and have someone speak on it.
async fn begin(mut socket: WebSocket, wire: Wire, opened: Opened) -> laravel::Result<()> {
    let is_telnyx = matches!(wire, Wire::Telnyx { .. });
    let (sid, call, token) = match opened {
        Opened::Named { sid, call, token } => (sid, call, token),
        Opened::Unnamed { sid, from, to } => {
            let Some(setting) = call_settings::saved().await? else {
                return Ok(());
            };
            let opening = laravel::resolve::<Openings>()
                .await?
                .take(&sid, [&from, &to], &setting.number);
            let Some(opening) = opening else {
                tracing::warn!("46elks opened a line, and it can't be told for which call");

                return Ok(());
            };

            (opening.sid, opening.call, opening.token)
        }
    };

    for greeting in wire.greeting() {
        if !send(&mut socket, greeting).await {
            return Ok(());
        }
    }

    let (hears, heard) = channel(MOST_HEARD);
    let (says, said) = channel(MOST_SAID);
    task::spawn(pass_on(socket, wire, hears, said));

    let phone = Phone { heard, says };

    if call == TO_NANO {
        let sid = (!is_telnyx).then_some(sid.as_str());

        actions::incoming_calls::carry(sid, &token, phone).await
    } else {
        actions::phone_calls::carry(sid, &call, &token, phone).await
    }
}

async fn send(socket: &mut WebSocket, message: String) -> bool {
    matches!(
        timeout(TAKES_WITHIN, socket.send(Message::Text(message.into()))).await,
        Ok(Ok(()))
    )
}

/// Carry everything between the line and whoever speaks on it, until either is gone.
async fn pass_on(mut socket: WebSocket, mut wire: Wire, hears: Sender<FromPhone>, mut said: Receiver<ToPhone>) {
    let is_ours_to_end = 'line: loop {
        let mark = wire.next_mark();

        tokio::select! {
            message = socket.recv() => match message {
                Some(Ok(Message::Text(text))) => match wire.read(&text) {
                    Some(FromPhone::Closed) => break false,
                    // If nobody listens for that long, some of it is lost...
                    Some(heard) => drop(hears.try_send(heard)),
                    None => {}
                },
                Some(Ok(Message::Close(_)) | Err(_)) | None => break false,
                Some(Ok(_)) => {}
            },
            message = said.recv() => {
                let Some(message) = message else { break true };

                for message in wire.write(message) {
                    if !send(&mut socket, message).await {
                        break 'line false;
                    }
                }
            }
            () = sleep_until(mark.unwrap_or_else(Instant::now)), if mark.is_some() => {
                if let Some(played) = wire.take_mark() {
                    drop(hears.try_send(played));
                }
            }
        }
    };

    if is_ours_to_end {
        hang_up(&mut socket, &mut wire).await;
    }

    // They may be gone already...
    let _ = timeout(TAKES_WITHIN, socket.send(Message::Close(None))).await;
}

/// Say goodbye, and wait for theirs where that matters.
async fn hang_up(socket: &mut WebSocket, wire: &mut Wire) {
    let goodbye = wire.goodbye();
    let waits = !goodbye.is_empty();

    for message in goodbye {
        if !send(socket, message).await {
            return;
        }
    }

    if waits {
        let _ = timeout(TAKES_WITHIN, async {
            while let Some(Ok(message)) = socket.recv().await {
                if let Message::Text(text) = message
                    && wire.read(&text) == Some(FromPhone::Closed)
                {
                    break;
                }
            }
        })
        .await;
    }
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
