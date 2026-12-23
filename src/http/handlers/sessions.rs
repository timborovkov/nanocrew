use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, Inertia, Page, props};
use laravel::prelude::*;
use laravel::rate_limit::Limit;

use crate::http::handlers::{nanos, push_subscriptions, registrations};
use crate::models::User;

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

    Ok(inertia::render("Auth/Login", props! { can_register }))
}

pub async fn store(auth: Auth<User>, form: Valid<Login>) -> laravel::Result<Redirect> {
    auth.attempt(&form.email, &form.password)
        .remember(true)
        .throttle(Limit::per_minute(5))
        .await?;

    Ok(Redirect::intended(nanos::index, ()))
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    auth: Auth<User>,
    inertia: Inertia,
    request: Request,
) -> laravel::Result<Redirect> {
    push_subscriptions::forget(&user, &request).await?;
    auth.logout().await?;

    inertia.clear_history();

    Ok(redirect!(create))
}
