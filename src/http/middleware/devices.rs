use laravel::auth::Auth;
use laravel::http::{Next, Request, Response, middleware};

use crate::actions::devices::{self, Browser};
use crate::models::User;

/// Know which device each login is on, and end the ones that someone logged out from elsewhere.
#[middleware]
pub async fn know_device(auth: Auth<User>, request: Request, next: Next) -> laravel::Result<Response> {
    // A page anyone may read has no session...
    let Ok(session) = request.session().cloned() else {
        return Ok(next.run(request).await);
    };
    let browser = Browser::of(&request);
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
            match devices::meet(&user, &session, &browser).await? {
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
        match devices::meet(&user, &session, &browser.remembers(&user)).await? {
            Some(new) => cookie = new,
            None => auth.logout_current_device().await?,
        }
    }

    Ok(match cookie {
        Some(cookie) => response.with_cookie(cookie),
        None => response,
    })
}
