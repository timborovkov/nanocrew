use std::time::Duration;

use axum::body::Bytes;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::http::HeaderMap;
use laravel::prelude::*;
use laravel::session::Session;
use laravel::{task, url};
use tokio::sync::oneshot;
use tokio::time::{Instant, interval, sleep, sleep_until, timeout};

use crate::actions::{approvals, devices, places, routine_runs, spaces, subagents, waiting};
use crate::models::{Nano, NanoPolicy, User};
use crate::services::controls::Controls;
use crate::services::feed::Feed;
use crate::services::runner::{Runner, Worker};
use crate::services::sandbox::{Desk, Desktop, FromPage, Sandbox, ScreenOf};

/// How long someone can watch in one go. A remote machine can't sleep meanwhile.
const WATCH_FOR: Duration = Duration::from_mins(10);
/// How long someone keeps control without doing anything. Their nano waits meanwhile.
const IDLE_FOR: Duration = Duration::from_mins(15);
/// How long a browser gets to answer that the connection is over.
const HEARS_WITHIN: Duration = Duration::from_secs(5);
const GOES_OFF_WITHIN: Duration = Duration::from_secs(1);
/// The nano waits for whoever had control as long as that's asked.
const SAYS_WHETHER_ON_WITHIN: Duration = Duration::from_secs(5);
pub(super) const PING_EVERY: Duration = Duration::from_secs(20);
/// How long to wait for someone who doesn't answer, like a laptop that was closed.
pub(super) const GONE_AFTER: Duration = Duration::from_mins(1);

/// Why it ended, for `resources/js/lib/screen.ts`.
pub(super) const ENDED: u16 = 1000;
const REFUSED: u16 = 4000;
pub(super) const PAUSED: u16 = 4001;
const EXPOSED: u16 = 4002;
const NOT_OPEN: u16 = 4003;
/// The connection ended, and the computer is still on, as far as anyone can tell. A program on the desktop
/// can do that to everyone there.
pub(super) const LOST: u16 = 4004;

/// Browsers take no more than this in the reason for closing.
const MAX_REASON_BYTES: usize = 123;
const MAX_MESSAGE_BYTES: usize = 1024 * 1024;
/// Someone who only watches has nothing to paste.
const MAX_WATCHERS_MESSAGE_BYTES: usize = 16 * 1024;

#[laravel::query]
pub struct Purpose {
    /// Which of its screens.
    #[default]
    pub screen: ScreenOf,
    /// Whether to use the screen, rather than only watch it.
    #[default]
    pub control: bool,
    /// Whether they were told that programs on the computer can see what they do, and still want to.
    #[default]
    pub exposed: bool,
    /// The subagent whose desktop it is, if it isn't the nano's. Nobody but the subagent uses that one.
    #[default]
    pub subagent: Option<u64>,
}

impl Purpose {
    fn desk(&self) -> Desk {
        self.subagent.map_or(Desk::Nano, Desk::Subagent)
    }
}

/// Connect a page to a screen of a nano's computer. While someone uses it, the nano waits.
#[expect(clippy::too_many_arguments, reason = "each is something the framework hands over")]
pub async fn show(
    Authenticated(user): Authenticated<User>,
    session: Session,
    nano: Nano,
    runner: Inject<Runner>,
    sandbox: Inject<Sandbox>,
    feed: Inject<Feed>,
    Query(purpose): Query<Purpose>,
    headers: HeaderMap,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> laravel::Result<Response> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    if !is_from_here(&headers) {
        return Err(laravel::abort(403));
    }

    if let Some(id) = purpose.subagent {
        subagents::watched(id, &nano, &user).await?;

        if purpose.control || purpose.screen != ScreenOf::Desktop {
            return Err(laravel::abort_with(
                422,
                "You can only watch what a subagent does on its desktop.",
            ));
        }
    }

    let Ok(upgrade) = upgrade else {
        return Err(laravel::abort_with(426, "This address is only for the live screen."));
    };
    let (opened, socket) = oneshot::channel();
    let control = purpose.control;
    let device_id = devices::current(&session);

    task::spawn(async move {
        let Ok(mut socket) = socket.await else { return };
        let viewer = Viewer { user: &user, device_id };
        let attended = attend(&mut socket, viewer, &nano, &runner, &sandbox, &purpose).await;

        // Using it may have turned the computer on...
        if purpose.control {
            feed.changed(&nano);
        }

        close(&mut socket, attended, &user).await;
    });

    Ok(Response::from_http(limited(upgrade, control).on_upgrade(
        async move |socket| {
            let _ = opened.send(socket);
        },
    )))
}

/// Take no longer messages than someone who's in control, or who only watches, has a reason to send.
pub fn limited(upgrade: WebSocketUpgrade, control: bool) -> WebSocketUpgrade {
    let limit = if control {
        MAX_MESSAGE_BYTES
    } else {
        MAX_WATCHERS_MESSAGE_BYTES
    };

    upgrade.max_message_size(limit).max_frame_size(limit)
}

/// Browsers let any site open a WebSocket here, with the cookies of whoever is looking.
pub fn is_from_here(headers: &HeaderMap) -> bool {
    let host = |address: &str| {
        address
            .split_once("://")
            .map(|(_, host)| host.trim_end_matches('/').to_owned())
    };
    let origin = headers
        .get("origin")
        .and_then(|origin| origin.to_str().ok())
        .and_then(host);

    origin.is_some() && (origin == host(&url::to("/")) || origin == host(&laravel::config().app.url))
}

/// Who looks at a screen, and where they're logged in.
#[derive(Clone, Copy)]
pub struct Viewer<'a> {
    pub user: &'a User,
    pub device_id: Option<u64>,
}

/// Show someone a screen, or let them use it. Returns what to close the connection with.
pub async fn attend(
    socket: &mut WebSocket,
    viewer: Viewer<'_>,
    nano: &Nano,
    runner: &Runner,
    sandbox: &Sandbox,
    purpose: &Purpose,
) -> laravel::Result<u16> {
    if !purpose.control {
        if !sandbox.is_running(&nano.sandbox).await? {
            return Err(laravel::abort_with(409, "The computer is asleep."));
        }

        // Only using it opens it...
        if purpose.screen == ScreenOf::Desktop && !sandbox.is_desktop_open(&nano.sandbox, purpose.desk()).await? {
            return Ok(NOT_OPEN);
        }

        return pass_on(socket, viewer, nano, sandbox, purpose).await;
    }

    // Its subagents have no browser, so they go on...
    let Some(mut worker) = runner.reserve_nano(nano.id) else {
        return Err(laravel::abort_with(
            409,
            "It’s busy, or someone is using its computer already. Try again when that’s done.",
        ));
    };
    let ended = use_screen(socket, viewer, nano, &mut worker, sandbox, purpose).await;
    // Before anything can expire. They may still have to say that they're done...
    let kept = routine_runs::wait_again(nano).await;

    // What came in meanwhile is waiting for this...
    drop(worker);
    runner.wake(nano.id)?;
    kept?;

    ended
}

async fn use_screen(
    socket: &mut WebSocket,
    viewer: Viewer<'_>,
    nano: &Nano,
    worker: &mut Worker,
    sandbox: &Sandbox,
    purpose: &Purpose,
) -> laravel::Result<u16> {
    if Nano::find_or_fail(nano.id).await?.archived_at.is_some() {
        return Err(laravel::abort_with(409, "This nano is archived. Restore it first."));
    }

    let user = viewer.user;
    let _control = laravel::resolve::<Controls>().await?.take(nano, user);
    laravel::resolve::<Feed>().await?.changed(nano);

    // Otherwise the browser would start again without them, and once more for the nano's next step...
    sandbox.block_hosts(&nano.sandbox, approvals::blocked_hosts(nano, user).await?);
    let _on = sandbox.keep_on(&nano.sandbox).await?;

    // What they type is for nobody else's eyes, on either screen...
    for screen in [ScreenOf::Browser, ScreenOf::Desktop] {
        sandbox.end_recording(&nano.sandbox, screen).await?;
    }

    match purpose.screen {
        ScreenOf::Browser => {
            if !sandbox.keeps_browser_apart(&nano.sandbox).await? {
                if !purpose.exposed {
                    return Ok(EXPOSED);
                }

                // Any command can reach the browser there...
                if !worker.take_all() {
                    return Err(laravel::abort_with(
                        409,
                        "Its subagents are using its computer. Try again when they’re done.",
                    ));
                }
            }

            waiting::browser_taken(nano).await?;
        }
        ScreenOf::Desktop => match sandbox.desktop(&nano.sandbox, true).await? {
            Desktop::Ready => {}
            Desktop::Small => {
                return Err(laravel::abort_with(
                    422,
                    "The desktop needs a computer with at least 1.5 GB of memory.",
                ));
            }
            Desktop::Missing => return Err(laravel::abort_with(422, "This computer’s image has no desktop.")),
        },
    }

    pass_on(socket, viewer, nano, sandbox, purpose).await
}

/// Connect someone to the screen for as long as they may use the nano. Watching ends when someone else
/// takes control.
async fn pass_on(
    socket: &mut WebSocket,
    Viewer { user, device_id }: Viewer<'_>,
    nano: &Nano,
    sandbox: &Sandbox,
    purpose: &Purpose,
) -> laravel::Result<u16> {
    let controls = laravel::resolve::<Controls>().await?;

    tokio::select! {
        // First, so nothing more is shown once someone has control, or they have left...
        biased;
        name = controls.until_taken(user, nano), if !purpose.control => {
            Err(laravel::abort_with(409, format!("{name} is using the computer.")))
        }
        left = spaces::until_they_leave(user, nano.space_id) => {
            left?;

            Err(laravel::abort_with(404, "You can’t use this nano any more."))
        }
        ended = devices::until_logged_out(user, device_id) => {
            ended?;

            // Their own browser may just have a new login, and its page connects again by itself...
            Ok(LOST)
        }
        ended = relay(socket, nano, sandbox, purpose) => ended,
    }
}

/// Pass on what the screen shows and what the person does, until either is gone or time is up.
async fn relay(socket: &mut WebSocket, nano: &Nano, sandbox: &Sandbox, purpose: &Purpose) -> laravel::Result<u16> {
    let control = purpose.control;
    let mut moves = sandbox.moves();
    let mut screen = match purpose.screen {
        ScreenOf::Browser => sandbox.screen(&nano.sandbox, control).await?,
        ScreenOf::Desktop => sandbox.desktop_screen(&nano.sandbox, purpose.desk(), control).await?,
    };
    let input = screen.input();
    let mut until = Instant::now() + if control { IDLE_FOR } else { WATCH_FOR };
    // Proxies cut off a connection that says nothing, and a screen may not change for minutes...
    let mut ping = interval(PING_EVERY);
    let mut heard = Instant::now();
    let mut page = if control {
        FromPage::who_uses()
    } else {
        FromPage::who_watches()
    };

    if purpose.screen == ScreenOf::Desktop {
        page = page.with_drawn_pointer();
    }

    loop {
        tokio::select! {
            shown = screen.read() => match shown? {
                Some(bytes) => {
                    if !reaches(socket, Message::Binary(bytes.into())).await {
                        return Ok(ENDED);
                    }
                }
                None => return Ok(why_it_stopped(sandbox, &nano.sandbox).await),
            },
            received = socket.recv() => {
                heard = Instant::now();

                match received {
                    Some(Ok(Message::Binary(bytes))) => {
                        if control && is_input(&bytes) {
                            until = heard + IDLE_FOR;
                        }

                        // A page leaves out what it may not do too, but anyone can write to this address...
                        let Some(bytes) = page.pass(&bytes) else { return Ok(ENDED) };

                        if !bytes.is_empty() {
                            input.send(&bytes).await?;
                        }
                    }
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
            // It's the screen of a computer the nano no longer has, and watching would keep it awake...
            _ = moves.changed() => return Ok(ENDED),
        }
    }
}

/// What to close a connection with that the computer ended.
pub(super) async fn why_it_stopped(sandbox: &Sandbox, name: &str) -> u16 {
    // One that's going off ends its programs first, and still counts as on then...
    sleep(GOES_OFF_WITHIN).await;

    match timeout(SAYS_WHETHER_ON_WITHIN, sandbox.is_running(name)).await {
        Ok(Ok(false)) => ENDED,
        _ => LOST,
    }
}

/// Say why it ended, and wait until they've heard it.
pub async fn close(socket: &mut WebSocket, attended: laravel::Result<u16>, user: &User) {
    let (code, reason) = match attended {
        Ok(code) => (code, String::new()),
        Err(error) => (REFUSED, places::told(error, user).await.to_string()),
    };
    let end = reason.floor_char_boundary(MAX_REASON_BYTES);

    // All of it, such as a command to run. Nothing else that's sent as text says why...
    if end < reason.len() && !reaches(socket, Message::Text(reason.as_str().into())).await {
        return;
    }

    let frame = CloseFrame {
        code,
        reason: reason[..end].into(),
    };

    // They may be gone already...
    if reaches(socket, Message::Close(Some(frame))).await {
        // Dropping what they sent just before resets the connection, and then they'd never see the reason...
        let _ = timeout(HEARS_WITHIN, async { while let Some(Ok(_)) = socket.recv().await {} }).await;
    }
}

/// Send something, unless nobody takes it.
pub(super) async fn reaches(socket: &mut WebSocket, message: Message) -> bool {
    matches!(timeout(GONE_AFTER, socket.send(message)).await, Ok(Ok(())))
}

/// Whether this is a key, the pointer or text to paste. A page also asks for new pictures all the time.
/// noVNC sends most keys as 255, with where they are on the keyboard.
fn is_input(message: &[u8]) -> bool {
    matches!(message.first(), Some(4..=6 | 255))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_a_person_does_counts_as_input() {
        assert!(is_input(&[4, 1, 0, 0, 0, 0, 0, 97]));
        assert!(is_input(&[255, 0, 0, 1, 0, 0, 0, 97, 0, 0, 0, 30]));
        assert!(!is_input(&[3, 1, 0, 0, 0, 0, 5, 0, 3, 32]));
    }
}
