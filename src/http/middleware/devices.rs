use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use axum::BoxError;
use axum::body::Body;
use futures_util::{StreamExt, stream};
use laravel::auth::Auth;
use laravel::http::header::{CACHE_CONTROL, LOCATION, SET_COOKIE};
use laravel::http::{IntoResponse, Next, Request, Response, StatusCode, middleware};
use laravel::time::SignedDuration;

use crate::actions::devices::{self, Browser, Came, Login};
use crate::actions::sso;
use crate::http::handlers::push_subscriptions;
use crate::models::User;

/// How long a browser waits before it asks again. It gives up after 20 times, which has to be longer
/// than a request counts as late.
const PATIENCE: Duration = Duration::from_millis(300);

/// How often to look whether someone was logged out while what they send still arrives.
const LOOK_EVERY: SignedDuration = SignedDuration::from_secs(1);

/// Someone logged out everywhere else, and their own browser gets new cookies. Whatever it had asked for
/// with the old ones may be answered after that, and must not touch the new ones. It asks again for a
/// page. This says nothing about the login, so a copy of the old cookies gets nothing either.
#[middleware]
pub async fn keep_new_cookies(request: Request, next: Next) -> laravel::Result<Response> {
    let Some(cookie) = devices::cookie_of(&request) else {
        return Ok(next.run(request).await);
    };
    let began_at = laravel::now().timestamp();
    // Two slashes at the start would be another site...
    let page = (request.method().is_safe() && !request.path().starts_with("//"))
        .then(|| request.uri().path_and_query().map(ToString::to_string))
        .flatten();

    if let Some(page) = &page
        && devices::is_late(&cookie, began_at).await
    {
        return Ok(ask_again(page).await);
    }

    let mut response = next.run(request).await;
    let is_new = response
        .headers()
        .get_all(SET_COOKIE)
        .iter()
        .any(|header| header.to_str().is_ok_and(devices::is_new_cookie));

    if is_new || !devices::is_late(&cookie, began_at).await {
        return Ok(response);
    }

    // Something that was done, such as a sign-in somewhere else, can't be done again. Only someone who
    // seems logged out has to ask again...
    let is_refused = response.status() == StatusCode::UNAUTHORIZED
        || response
            .headers()
            .get(LOCATION)
            .and_then(|location| location.to_str().ok())
            .is_some_and(|location| location.ends_with("/login") && !location.contains("/settings/"));

    match page.filter(|_| is_refused) {
        Some(page) => Ok(ask_again(&page).await),
        None => {
            response.headers_mut().remove(SET_COOKIE);

            Ok(response)
        }
    }
}

async fn ask_again(page: &str) -> Response {
    tokio::time::sleep(PATIENCE).await;

    (
        StatusCode::TEMPORARY_REDIRECT,
        [(LOCATION, page), (CACHE_CONTROL, "no-store")],
    )
        .into_response()
}

/// Know which device each login is on, and end the ones that someone logged out from elsewhere.
#[middleware]
pub async fn know_device(auth: Auth<User>, request: Request, next: Next) -> laravel::Result<Response> {
    // A page anyone may read has no session...
    let Ok(session) = request.session().cloned() else {
        return Ok(next.run(request).await);
    };
    let browser = Browser::of(&request);
    let push = push_subscriptions::this_device(&request);
    let before = devices::current(&session);
    devices::leave_old_session(&session, &browser).await?;
    let was_logged_in = devices::has_login(&session);
    // This also logs in someone whose browser remembers them...
    let user = auth.user().await?;
    let mut cookie = None;

    if let Some(user) = user.filter(|_| devices::has_login(&session)) {
        let is_ended = match devices::current(&session) {
            Some(_) => !devices::still_counts(&user, &session, &browser).await?,
            // One from before there were devices, which logging out elsewhere couldn't find...
            None => was_logged_in && user.logged_out_elsewhere_at.is_some(),
        };

        if is_ended {
            auth.logout_current_device().await?;
        } else if devices::current(&session).is_none() {
            match devices::meet(&user, &session, &browser, Came::Remembered).await? {
                Some(new) => cookie = new,
                None => auth.logout_current_device().await?,
            }
        }
    }

    // Or this person came another way, or too long ago...
    if devices::has_login(&session) && sso::required().await?.is_some() && !devices::is_proved(&session).await? {
        if let Some(user) = auth.user().await? {
            devices::leave(&user, &session).await?;
        }

        auth.logout_current_device().await?;
    }

    let (request, was_cut_off) = match devices::current(&session) {
        Some(_) if !request.method().is_safe() => watch_body(request, Login::of(&session)),
        _ => (request, Arc::default()),
    };
    let response = next.run(request).await;

    if was_cut_off.load(Ordering::Relaxed) {
        return Err(laravel::abort(401));
    }

    // They logged in just now, whichever way...
    if cookie.is_none()
        && devices::has_login(&session)
        && devices::current(&session).is_none()
        && let Some(user) = auth.user().await?
    {
        match devices::meet(&user, &session, &browser.remembers(&user), Came::LoggingIn).await? {
            Some(new) => cookie = new,
            None => auth.logout_current_device().await?,
        }
    }

    devices::save_proof(&session).await?;

    if let Some(push) = push
        && devices::current(&session).is_some_and(|now| Some(now) != before)
        && let Some(user) = auth.user().await?
    {
        devices::move_push(&session, &user, push).await?;
    }

    Ok(match cookie {
        Some(cookie) => response.with_cookie(cookie),
        None => response,
    })
}

/// A body can take minutes to arrive, and its sender may be logged out meanwhile. Look again while it
/// does, so nothing gets to a handler more than a moment later. What lasts is still saved with its `Login`,
/// because a handler can take long too.
fn watch_body(request: Request, login: Login) -> (Request, Arc<AtomicBool>) {
    let was_cut_off = Arc::new(AtomicBool::new(false));
    let (parts, body) = request.into_http().into_parts();
    let state = (body.into_data_stream(), laravel::now().timestamp(), was_cut_off.clone());

    let pieces = stream::try_unfold(state, move |(mut body, mut looked_at, was_cut_off)| {
        let login = login.clone();

        async move {
            let piece = body.next().await.transpose()?;
            let now = laravel::now().timestamp();

            // The end can come long after the rest, and only then does a handler get it...
            if piece.is_none() || now > looked_at + LOOK_EVERY {
                if !login.counts().await? {
                    was_cut_off.store(true, Ordering::Relaxed);

                    return Err("they were logged out meanwhile".into());
                }

                looked_at = now;
            }

            Ok::<_, BoxError>(piece.map(|piece| (piece, (body, looked_at, was_cut_off))))
        }
    });
    let body = Body::from_stream(pieces);

    (
        Request::from_http(axum::http::Request::from_parts(parts, body)),
        was_cut_off,
    )
}
