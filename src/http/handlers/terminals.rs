use axum::body::Bytes;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::http::HeaderMap;
use laravel::prelude::*;
use laravel::session::Session;
use laravel::task;
use serde::Deserialize;
use std::time::Duration;
use tokio::sync::oneshot;
use tokio::time::{Instant, interval, sleep_until};

use super::screens::{
    ENDED, GONE_AFTER, LOST, MAX_REASON_BYTES, PAUSED, PING_EVERY, REFUSED, Viewer, is_from_here, limited, reaches,
    why_it_stopped,
};
use crate::actions::{devices, places, spaces};
use crate::models::{Nano, NanoPolicy, User};
use crate::services::feed::Feed;
use crate::services::sandbox::{Said, Sandbox, Size, Terminal};

/// How long one stays open while nobody types. What a program says doesn't count, or one that never stops
/// would keep a machine on that costs money.
const IDLE_FOR: Duration = Duration::from_mins(30);
/// How much may be on its way to a page that hasn't drawn it yet.
const MAX_UNREAD_BYTES: usize = 512 * 1024;

#[laravel::query]
pub struct Shape {
    #[default = 80]
    pub columns: u16,
    #[default = 24]
    pub rows: u16,
}

/// What a page says besides what's typed.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Told {
    Resize(Size),
    /// It has drawn this many bytes.
    Read(usize),
}

/// Connect a page to a new terminal on a nano's computer. The nano doesn't wait for it: its own commands and
/// those of its subagents share the computer too.
#[expect(clippy::too_many_arguments, reason = "each is something the framework hands over")]
pub async fn show(
    Authenticated(user): Authenticated<User>,
    session: Session,
    nano: Nano,
    sandbox: Inject<Sandbox>,
    feed: Inject<Feed>,
    Query(shape): Query<Shape>,
    headers: HeaderMap,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> laravel::Result<Response> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    if !is_from_here(&headers) {
        return Err(laravel::abort(403));
    }

    let Ok(upgrade) = upgrade else {
        return Err(laravel::abort_with(426, "This address is only for a terminal."));
    };
    let (opened, socket) = oneshot::channel();
    let device_id = devices::current(&session);
    let size = Size::new(shape.columns, shape.rows);

    task::spawn(async move {
        let Ok(mut socket) = socket.await else { return };
        let viewer = Viewer { user: &user, device_id };
        let attended = attend(&mut socket, viewer, &nano, &sandbox, &feed, size).await;

        close(&mut socket, attended, &user).await;
    });

    Ok(Response::from_http(limited(upgrade, true).on_upgrade(
        async move |socket| {
            let _ = opened.send(socket);
        },
    )))
}

/// Say why it ended, for `resources/js/lib/terminal.ts`.
async fn close(socket: &mut WebSocket, attended: laravel::Result<u16>, user: &User) {
    let (code, reason) = match attended {
        Ok(code) => (code, String::new()),
        Err(error) => (REFUSED, places::told(error, user).await.to_string()),
    };
    let end = reason.floor_char_boundary(MAX_REASON_BYTES);
    let frame = CloseFrame {
        code,
        reason: reason[..end].into(),
    };

    // They may be gone already...
    reaches(socket, Message::Close(Some(frame))).await;
}

/// Let someone use a terminal on a nano's computer. Returns what to close the connection with.
pub async fn attend(
    socket: &mut WebSocket,
    Viewer { user, device_id }: Viewer<'_>,
    nano: &Nano,
    sandbox: &Sandbox,
    feed: &Feed,
    size: Size,
) -> laravel::Result<u16> {
    takes_work(nano).await?;
    let _on = sandbox.keep_on(&nano.sandbox).await?;

    // Starting takes a moment, and it may have been archived in it...
    if let Err(refused) = takes_work(nano).await {
        sandbox.interrupt(&nano.sandbox).await?;

        return Err(refused);
    }

    feed.changed(nano);

    // Commands there could see what someone else does in the browser, and a person would do that unseen...
    if !sandbox.keeps_browser_apart(&nano.sandbox).await? {
        return Err(laravel::abort_with(
            422,
            "The terminal needs a newer computer image, which keeps commands and the browser apart.",
        ));
    }

    let used = async {
        let terminal = sandbox.terminal(&nano.sandbox, None, size).await?;

        relay(socket, sandbox, &nano.sandbox, terminal).await
    };

    tokio::select! {
        // First, so nothing more gets through once they have left...
        biased;
        left = spaces::until_they_leave(user, nano.space_id) => {
            left?;

            Err(laravel::abort_with(404, "You can\u{2019}t use this nano any more."))
        }
        ended = devices::until_logged_out(user, device_id) => {
            ended?;

            Ok(LOST)
        }
        ended = used => ended,
    }
}

async fn takes_work(nano: &Nano) -> laravel::Result<()> {
    if Nano::find_or_fail(nano.id).await?.archived_at.is_some() {
        return Err(laravel::abort_with(409, "This nano is archived. Restore it first."));
    }

    Ok(())
}

/// Pass on what's typed and what the terminal says, until either is gone or nobody types any more.
async fn relay(socket: &mut WebSocket, sandbox: &Sandbox, name: &str, mut terminal: Terminal) -> laravel::Result<u16> {
    let input = terminal.input();
    let mut moves = sandbox.moves();
    let mut until = Instant::now() + IDLE_FOR;
    // Proxies cut off a connection that says nothing...
    let mut ping = interval(PING_EVERY);
    let mut heard = Instant::now();
    let mut unread = 0;

    loop {
        tokio::select! {
            said = terminal.read(), if unread < MAX_UNREAD_BYTES => match said? {
                Said::Output(output) => {
                    unread += output.len();

                    if !reaches(socket, Message::Binary(output.into())).await {
                        return Ok(ENDED);
                    }
                }
                Said::Ended => return Ok(ENDED),
                Said::Lost => return Ok(why_it_stopped(sandbox, name).await),
            },
            received = socket.recv() => {
                heard = Instant::now();

                match received {
                    Some(Ok(Message::Binary(typed))) => {
                        until = heard + IDLE_FOR;
                        input.send(&typed).await?;
                    }
                    Some(Ok(Message::Text(told))) => match serde_json::from_str(&told) {
                        Ok(Told::Resize(size)) => input.resize(size).await?,
                        Ok(Told::Read(bytes)) => unread = unread.saturating_sub(bytes),
                        Err(_) => return Ok(ENDED),
                    },
                    Some(Ok(Message::Close(_)) | Err(_)) | None => return Ok(ENDED),
                    Some(Ok(_)) => {}
                }
            }
            _ = ping.tick() => {
                // Every browser answers these by itself...
                if heard.elapsed() > GONE_AFTER || !reaches(socket, Message::Ping(Bytes::new())).await {
                    return Ok(ENDED);
                }
            }
            () = sleep_until(until) => return Ok(PAUSED),
            // Nanos have their computers somewhere else now...
            _ = moves.changed() => return Ok(ENDED),
        }
    }
}
