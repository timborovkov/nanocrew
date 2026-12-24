use laravel::auth::Auth;
use laravel::hash::PasswordHash;
use laravel::prelude::*;
use laravel::session::Session;

use crate::actions::{confirmations as confirmed, devices};
use crate::http::handlers::{confirmations, push_subscriptions};
use crate::models::User;

/// Log out everywhere but here.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    auth: Auth<User>,
    session: Session,
    request: Request,
) -> laravel::Result<Redirect> {
    confirmations::ensure(&user, &session, &request).await?;
    log_out_elsewhere(&user, &auth, &session, &request, None).await?;

    Ok(Redirect::back())
}

/// Log out everywhere but here, with a new password if they chose one.
pub async fn log_out_elsewhere(
    user: &User,
    auth: &Auth<User>,
    session: &Session,
    request: &Request,
    password: Option<PasswordHash>,
) -> laravel::Result<()> {
    let kept = push_subscriptions::this_device(request);
    let user = devices::end_others(user, session, password, kept).await?;
    // This browser remembers them with what just stopped working...
    auth.login(&user).remember(true).await?;

    confirmed::end(&user, request).await
}
