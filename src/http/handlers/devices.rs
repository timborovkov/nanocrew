use laravel::auth::Auth;
use laravel::hash::PasswordHash;
use laravel::prelude::*;
use laravel::session::Session;

use crate::actions::audit;
use crate::actions::confirmations::{Confirmation, Purpose};
use crate::actions::devices;
use crate::http::handlers::push_subscriptions;
use crate::models::{Did, User};

/// Log out everywhere but here.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    auth: Auth<User>,
    session: Session,
    request: Request,
) -> laravel::Result<Redirect> {
    let confirmation = Confirmation::of(&user, &session, &request, Purpose::Login);
    confirmation.ensure().await?;
    log_out_elsewhere(&user, &auth, &session, &request, &confirmation, None).await?;

    audit::by(&user, Did::LoggedOutElsewhere).save().await?;

    Ok(Redirect::back())
}

/// Log out everywhere but here, with a new password if they chose one.
pub async fn log_out_elsewhere(
    user: &User,
    auth: &Auth<User>,
    session: &Session,
    request: &Request,
    confirmation: &Confirmation,
    password: Option<PasswordHash>,
) -> laravel::Result<()> {
    let kept = push_subscriptions::this_device(request);
    let user = devices::end_others(user, session, confirmation, password, kept).await?;
    // This browser remembers them with what just stopped working...
    auth.login(&user).remember(true).await?;

    confirmation.end().await
}
