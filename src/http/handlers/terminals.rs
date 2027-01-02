use axum::body::Bytes;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::http::HeaderMap;
use laravel::prelude::*;
use laravel::session::Session;
use laravel::task;
use serde::Deserialize;
use std::collections::VecDeque;
use std::time::Duration;
use tokio::sync::oneshot;
use tokio::time::{Instant, interval, sleep_until};

use super::screens::{
    ENDED, GONE_AFTER, LOST, PAUSED, PING_EVERY, Viewer, close, is_from_here, limited, reaches, why_it_stopped,
};
use crate::actions::{audit, devices, spaces};
use crate::models::{Did, Nano, NanoPolicy, User};
use crate::services::feed::Feed;
use crate::services::open_terminals::{Back, Had, Kept, OpenTerminals, Whose};
use crate::services::sandbox::{Said, Sandbox, Size, Terminal};

/// How long one stays open while nobody types. What a program says doesn't count, or one that never stops
/// would keep a machine on that costs money.
const IDLE_FOR: Duration = Duration::from_mins(30);
/// How much may be on its way to a page that hasn't drawn it yet.
const MAX_UNREAD_BYTES: usize = 512 * 1024;
/// How long a terminal waits for a page that lost its connection, such as on a laptop that sleeps. Its computer
/// stays on meanwhile, which can cost money.
const BACK_WITHIN: Duration = Duration::from_mins(10);
/// A page gives up on a connection that nothing comes from, and on a slow one it only sees whole messages.
const PIECE_BYTES: usize = 16 * 1024;
const MAX_ID_BYTES: usize = 64;
/// What a page closes a connection with that it gave up on. Any other way to close it ends the terminal.
const COMES_BACK: u16 = 4010;
/// The terminal that a page came back to is over.
const OVER: u16 = 4005;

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
    Read(u64),
    /// It wants to know whether the connection still works, which a browser doesn't say.
    Asks,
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
    terminals: Inject<OpenTerminals>,
    Query(shape): Query<Shape>,
    Query(which): Query<Which>,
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
        let Ok(socket) = socket.await else { return };
        let viewer = Viewer { user: &user, device_id };
        let Some(mut page) = which.page(socket, &terminals, viewer, &nano.sandbox).await else {
            return;
        };
        let attended = attend(&mut page, viewer, &nano, &sandbox, &feed, size).await;

        page.close(attended, &user).await;
    });

    Ok(Response::from_http(limited(upgrade, true).on_upgrade(
        async move |socket| {
            let _ = opened.send(socket);
        },
    )))
}

/// Let someone use a terminal on a nano's computer. Returns what to close the connection with.
pub async fn attend(
    page: &mut Page,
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

    audit::by(user, Did::TerminalOpened).on(nano).save().await?;
    let used = async {
        let terminal = sandbox.terminal(&nano.sandbox, None, size).await?;

        relay(page, sandbox, &nano.sandbox, terminal).await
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

/// Pass on what's typed and what the terminal says, until it ends, its page is gone or nobody types any more.
pub(super) async fn relay(
    page: &mut Page,
    sandbox: &Sandbox,
    name: &str,
    mut terminal: Terminal,
) -> laravel::Result<u16> {
    let input = terminal.input();
    let mut moves = sandbox.moves();
    let mut until = Instant::now() + IDLE_FOR;
    // Proxies cut off a connection that says nothing...
    let mut ping = interval(PING_EVERY);
    // Turning the computer on can take longer than a page may stay silent...
    page.heard = Instant::now();

    loop {
        if page.is_gone() {
            return Ok(ENDED);
        }

        let is_behind = page.unread.len() >= MAX_UNREAD_BYTES;
        let awaited_until = page.awaited_until();

        tokio::select! {
            said = terminal.read(), if !is_behind => match said? {
                Said::Output(output) => page.show(output).await,
                Said::Ended => return Ok(ENDED),
                Said::Lost => return Ok(why_it_stopped(sandbox, name).await),
            },
            next = page.next() => match next {
                Next::Back(back) => page.take(back).await,
                Next::Heard(Message::Binary(typed)) => {
                    until = Instant::now() + IDLE_FOR;
                    input.send(&typed).await?;
                }
                Next::Heard(Message::Text(told)) => match serde_json::from_str(&told) {
                    Ok(Told::Resize(size)) => input.resize(size).await?,
                    Ok(Told::Read(bytes)) => page.has_drawn(bytes),
                    Ok(Told::Asks) => page.send(Message::Text("here".into())).await,
                    Err(_) => return Ok(ENDED),
                },
                // It gave up on this connection, and makes another...
                Next::Heard(Message::Close(Some(frame))) if frame.code == COMES_BACK => page.lose(),
                Next::Heard(Message::Close(_)) => {
                    // It wants no more of this...
                    page.kept = None;

                    return Ok(ENDED);
                }
                Next::Lost => page.lose(),
                Next::Heard(_) => {}
            },
            _ = ping.tick() => page.check().await,
            () = sleep_until(until) => return Ok(PAUSED),
            () = sleep_until(awaited_until) => return Ok(ENDED),
            // Nanos have their computers somewhere else now...
            _ = moves.changed() => return Ok(ENDED),
        }
    }
}

/// The page that shows a terminal. It can lose its connection and come back with another one.
pub struct Page {
    socket: Option<WebSocket>,
    /// Lets it come back.
    kept: Option<Kept>,
    /// It came back while it was sent something.
    back: Option<Back>,
    /// When it was last heard. Every browser answers a ping by itself.
    heard: Instant,
    /// What it was sent and hasn't drawn yet, as far as anyone knows. It gets that again if it comes back without.
    unread: VecDeque<u8>,
    drawn: u64,
}

impl Page {
    pub fn new(socket: WebSocket, kept: Option<Kept>) -> Self {
        Self {
            socket: Some(socket),
            kept,
            back: None,
            heard: Instant::now(),
            unread: VecDeque::new(),
            drawn: 0,
        }
    }

    /// Tell it why the terminal ended. One that's away hears that, and the last of what was said, when it's back.
    pub async fn close(mut self, attended: laravel::Result<u16>, user: &User) {
        let code = match attended {
            Ok(code @ (ENDED | PAUSED)) if self.kept.is_some() && self.drawn > 0 => code,
            attended => {
                // Whoever comes back from now on is too late...
                self.kept = None;

                if let Some(mut socket) = self.socket {
                    close(&mut socket, attended, user).await;
                }

                return;
            }
        };
        let until = self.awaited_until();

        loop {
            let reason = "".into();
            self.send(Message::Close(Some(CloseFrame { code, reason }))).await;

            let Some(back) = self.missed_the_end(until).await else {
                return;
            };
            self.take(back).await;
        }
    }

    /// Wait until the page is back. Nothing, if it heard that this is over, or isn't back in time.
    async fn missed_the_end(&mut self, until: Instant) -> Option<Back> {
        loop {
            tokio::select! {
                next = self.next() => match next {
                    Next::Back(back) => return Some(back),
                    Next::Heard(Message::Close(Some(frame))) if frame.code == COMES_BACK => self.lose(),
                    // A browser answers this by itself...
                    Next::Heard(Message::Close(_)) => return None,
                    Next::Heard(_) => {}
                    Next::Lost => self.lose(),
                },
                () = sleep_until(until) => return None,
            }
        }
    }

    /// Whether it lost its connection and can't come back. One that never drew anything has nothing to come back to.
    fn is_gone(&self) -> bool {
        self.socket.is_none() && self.back.is_none() && (self.kept.is_none() || self.drawn == 0)
    }

    fn lose(&mut self) {
        self.socket = None;
    }

    /// Until when the terminal waits for it. While it's there, that only moves on.
    fn awaited_until(&self) -> Instant {
        self.heard + BACK_WITHIN
    }

    async fn show(&mut self, output: Vec<u8>) {
        self.unread.extend(&output);
        self.send(Message::Binary(output.into())).await;
    }

    /// Send it something, unless it's away. One that can't be reached any more doesn't keep it from coming back.
    async fn send(&mut self, message: Message) {
        let Some(socket) = &mut self.socket else { return };

        tokio::select! {
            reached = reaches(socket, message) => {
                if !reached {
                    self.lose();
                }
            }
            back = comes_back(&mut self.kept) => self.back = Some(back),
        }
    }

    /// What it does next. Dropping this partway loses nothing.
    async fn next(&mut self) -> Next {
        if let Some(back) = self.back.take() {
            return Next::Back(back);
        }

        tokio::select! {
            received = hears(&mut self.socket) => match received {
                Some(Ok(message)) => {
                    self.heard = Instant::now();

                    Next::Heard(message)
                }
                Some(Err(_)) | None => Next::Lost,
            },
            back = comes_back(&mut self.kept) => Next::Back(back),
        }
    }

    /// Go on with its new connection, from where the old one ended.
    async fn take(&mut self, Back { socket, had }: Back) {
        self.socket = Some(*socket);
        self.heard = Instant::now();
        self.has_drawn(had.drawn.saturating_sub(self.drawn));

        let got = had.got.saturating_sub(self.drawn);
        let got = usize::try_from(got).unwrap_or(usize::MAX).min(self.unread.len());
        let missed: Vec<u8> = self.unread.range(got..).copied().collect();

        for piece in missed.chunks(PIECE_BYTES) {
            self.send(Message::Binary(Bytes::copy_from_slice(piece))).await;

            // It's back once more, and says anew what it has...
            if self.back.is_some() {
                return;
            }
        }
    }

    fn has_drawn(&mut self, bytes: u64) {
        let bytes = usize::try_from(bytes).unwrap_or(usize::MAX).min(self.unread.len());

        self.unread.drain(..bytes);
        self.drawn += bytes as u64;
    }

    async fn check(&mut self) {
        if self.heard.elapsed() > GONE_AFTER {
            self.lose();
        } else {
            self.send(Message::Ping(Bytes::new())).await;
        }
    }
}

enum Next {
    Heard(Message),
    /// Its connection is gone.
    Lost,
    Back(Back),
}

async fn hears(socket: &mut Option<WebSocket>) -> Option<Result<Message, axum::Error>> {
    match socket {
        Some(socket) => socket.recv().await,
        None => std::future::pending().await,
    }
}

async fn comes_back(kept: &mut Option<Kept>) -> Back {
    match kept {
        Some(kept) => kept.comes_back().await,
        None => std::future::pending().await,
    }
}

/// Which terminal a page means, if it says so.
#[laravel::query]
pub struct Which {
    /// What the page calls it.
    pub id: Option<String>,
    /// When it comes back, how much it got of what the terminal said, and how much of that it has drawn.
    pub got: Option<u64>,
    #[default]
    pub drawn: u64,
}

impl Which {
    /// Whose terminal it is, if a page can come back to it. Not without a login, which could be anybody's.
    fn whose(&self, user: &User, device_id: Option<u64>, sandbox: &str) -> Option<(&str, Whose)> {
        let id = self.id.as_deref().filter(|id| (1..=MAX_ID_BYTES).contains(&id.len()))?;

        Some((
            id,
            Whose {
                user_id: user.id,
                device_id: device_id?,
                sandbox: sandbox.to_owned(),
            },
        ))
    }

    /// The page for a new terminal. Nothing, if the page was there before, and is with its terminal again or was
    /// told that it's over.
    pub(super) async fn page(
        &self,
        mut socket: WebSocket,
        all: &OpenTerminals,
        Viewer { user, device_id }: Viewer<'_>,
        sandbox: &str,
    ) -> Option<Page> {
        let whose = self.whose(user, device_id, sandbox);

        let Some(got) = self.got else {
            let kept = whose.and_then(|(id, whose)| all.keep(id, whose));

            return Some(Page::new(socket, kept));
        };

        if let Some((id, whose)) = whose {
            let had = Had { got, drawn: self.drawn };
            let back = Back {
                socket: Box::new(socket),
                had,
            };

            match all.come_back(id, &whose, back).await {
                Ok(()) => return None,
                Err(back) => socket = *back.socket,
            }
        }

        close(&mut socket, Ok(OVER), user).await;

        None
    }
}
