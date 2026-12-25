use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, Inertia, Page, props};
use laravel::prelude::*;
use laravel::rate_limit::Limit;
use laravel::session::Session;

use crate::actions::devices;
use crate::http::handlers::{invites, nanos, push_subscriptions, registrations};
use crate::models::User;
use crate::services::passkeys::Site;

#[laravel::input]
#[validate(anyone)]
pub struct Login {
    #[transform(lowercase)]
    #[validate(required, email)]
    pub email: String,
    #[validate(required)]
    pub password: Password,
}

#[laravel::auth::page(login)]
pub async fn create() -> laravel::Result<Page> {
    let can_register = registrations::is_open().await?;

    Ok(inertia::render(
        "Auth/Login",
        props! {
            can_register,
            // Where passkeys work, if anywhere. The page offers them only there...
            passkey_origin => Site::here().map(|site| site.origin),
        },
    ))
}

pub async fn store(auth: Auth<User>, session: Session, form: Valid<Login>) -> laravel::Result<Redirect> {
    auth.attempt(&form.email, &form.password)
        .remember(true)
        .throttle(Limit::per_minute(5))
        .await?;

    Ok(go_on(&session))
}

/// Where someone goes who just logged in.
pub fn go_on(session: &Session) -> Redirect {
    // They were about to answer one, so that page comes first...
    if invites::opened(session).is_some() {
        return redirect!(invites::show);
    }

    Redirect::intended(nanos::index, ())
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    auth: Auth<User>,
    session: Session,
    inertia: Inertia,
    request: Request,
) -> laravel::Result<Redirect> {
    push_subscriptions::forget(&user, &request).await?;
    devices::leave(&user, &session).await?;
    auth.logout().await?;

    inertia.clear_history();

    Ok(redirect!(create))
}
