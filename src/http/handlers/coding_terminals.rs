use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::ws::{WebSocket, WebSocketUpgrade};
use axum::http::HeaderMap;
use laravel::prelude::*;
use laravel::session::Session;
use laravel::task;
use tokio::sync::oneshot;

use super::screens::{LOST, close, is_from_here, limited};
use super::terminals::relay;
use crate::actions::devices::{self, Login};
use crate::actions::{coding, coding_agents};
use crate::models::{CodingAgent, User};
use crate::services::sandbox::{Sandbox, Size};

#[laravel::query]
pub struct Opening {
    #[default = 80]
    pub columns: u16,
    #[default = 24]
    pub rows: u16,
    /// Have this agent sign them in, instead of a shell.
    pub sign_in: Option<CodingAgent>,
}

/// Connect a page to a terminal on the caller's own coding computer. The first one makes it.
pub async fn show(
    Authenticated(user): Authenticated<User>,
    session: Session,
    sandbox: Inject<Sandbox>,
    Query(opening): Query<Opening>,
    headers: HeaderMap,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> laravel::Result<Response> {
    if !is_from_here(&headers) {
        return Err(laravel::abort(403));
    }

    let Ok(upgrade) = upgrade else {
        return Err(laravel::abort_with(426, "This address is only for a terminal."));
    };
    let (opened, socket) = oneshot::channel();
    let login = Login::of(&session);

    task::spawn(async move {
        let Ok(mut socket) = socket.await else { return };
        let attended = attend(&mut socket, &user, &login, &sandbox, &opening).await;
        close(&mut socket, attended, &user).await;

        // They may have signed in or out, however it ended...
        if let Err(error) = coding::look_at_sign_in(&user, &sandbox).await {
            laravel::report(error);
        }
    });

    Ok(Response::from_http(limited(upgrade, true).on_upgrade(
        async move |socket| {
            let _ = opened.send(socket);
        },
    )))
}

/// Let someone use a terminal there. Returns what to close the connection with.
pub async fn attend(
    socket: &mut WebSocket,
    user: &User,
    login: &Login,
    sandbox: &Sandbox,
    opening: &Opening,
) -> laravel::Result<u16> {
    if sandbox.is_offline() {
        return Err(laravel::abort_with(
            422,
            "Computers have no internet access here, which coding agents need.",
        ));
    }

    let computer = coding::computer_for(user, login).await?;
    let _on = sandbox.keep_on(&computer.sandbox).await?;

    // An older image loses the sign-in with every new container...
    if !sandbox.keeps_browser_apart(&computer.sandbox).await? {
        return Err(laravel::abort_with(422, "Coding agents need a newer computer image."));
    }

    let command = opening.sign_in.map(coding_agents::sign_in);
    let size = Size::new(opening.columns, opening.rows);

    let used = async {
        let terminal = sandbox.terminal(&computer.sandbox, command.as_deref(), size).await?;

        relay(socket, sandbox, &computer.sandbox, terminal).await
    };

    tokio::select! {
        biased;
        ended = devices::until_logged_out(user, login.device_id()) => {
            ended?;

            Ok(LOST)
        }
        ended = used => ended,
    }
}
