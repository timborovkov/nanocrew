use laravel::auth::Auth;
use std::time::Duration;

use laravel::http::header::{CACHE_CONTROL, LOCATION, SET_COOKIE};
use laravel::http::{IntoResponse, Next, Request, Response, StatusCode, middleware};

use crate::actions::devices::{self, Browser, Came};
use crate::models::User;

/// How long a browser waits before it asks again. It gives up after 20 times, which has to be longer
/// than a request counts as late.
const PATIENCE: Duration = Duration::from_millis(300);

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

    let response = next.run(request).await;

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

    Ok(match cookie {
        Some(cookie) => response.with_cookie(cookie),
        None => response,
    })
}
