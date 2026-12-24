use laravel::auth::Auth;
use laravel::prelude::*;
use laravel::session::Session;

use crate::actions::{devices, push};
use crate::http::handlers::{confirmations, push_subscriptions};
use crate::models::User;

/// Log out everywhere but here.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    auth: Auth<User>,
    session: Session,
    request: Request,
) -> laravel::Result<Redirect> {
    confirmations::ensure(&user, &session).await?;
    log_out_elsewhere(&user, &auth, &session, &request).await?;

    Ok(Redirect::back())
}

pub async fn log_out_elsewhere(
    user: &User,
    auth: &Auth<User>,
    session: &Session,
    request: &Request,
) -> laravel::Result<()> {
    let user = devices::end_others(user, session).await?;
    // This browser remembers them with what just stopped working...
    auth.login(&user).remember(true).await?;
    // Whoever has a lost phone would still read what nanos say...
    push::end_others(&user, push_subscriptions::this_device(request)).await
}
