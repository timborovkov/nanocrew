use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::model::create;
use laravel::prelude::*;

use crate::config::services::Registration;
use crate::http::handlers::nanos;
use crate::models::User;

#[laravel::input]
#[validate(anyone)]
pub struct SignUp {
    #[validate(required, max_length(255))]
    pub name: String,
    #[transform(lowercase)]
    #[validate(required, email, max_length(255), unique(User::email))]
    pub email: String,
    #[validate(required, password, confirmed)]
    pub password: Password,
}

/// The first person to sign up owns the install. After that, sign-up is off unless enabled.
pub async fn is_open() -> laravel::Result<bool> {
    if laravel::config().section::<Registration>().open {
        return Ok(true);
    }

    Ok(User::query().count().await? == 0)
}

pub async fn create() -> laravel::Result<Page> {
    ensure_open().await?;

    Ok(inertia::render("Auth/Register", props! {}))
}

pub async fn store(auth: Auth<User>, Valid(form): Valid<SignUp>) -> laravel::Result<Redirect> {
    // Check and insert under one write lock, so two people can't both become the first user...
    let user = laravel::db::transaction(async |_tx| {
        ensure_open().await?;

        create!(User {
            name: &form.name,
            email: &form.email,
            password: &form.password,
        })
        .await
    })
    .await?;

    auth.login(&user).remember(true).await?;

    Ok(redirect!(nanos::index))
}

async fn ensure_open() -> laravel::Result<()> {
    laravel::abort_unless(is_open().await?, 404)
}
