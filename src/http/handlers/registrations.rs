use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;
use subtle::ConstantTimeEq;

use crate::actions::spaces::{self, NewAccount};
use crate::actions::sso;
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
    #[validate(max_length(255))]
    pub code: Option<String>,
}

/// The first person to sign up owns the install. After that, sign-up is off unless enabled, and also when
/// single sign-on is the only way in.
pub async fn is_open() -> laravel::Result<bool> {
    if User::query().count().await? == 0 {
        return Ok(true);
    }

    // A new account would come with a password, which wouldn't log anyone in...
    Ok(laravel::config().section::<Registration>().open && sso::required().await?.is_none())
}

pub async fn create() -> laravel::Result<Page> {
    ensure_open().await?;

    Ok(inertia::render(
        "Auth/Register",
        props! {
            needs_code => first_code().await?.is_some(),
            lacks_code => lacks_code().await?,
        },
    ))
}

pub async fn store(auth: Auth<User>, Valid(form): Valid<SignUp>) -> laravel::Result<Redirect> {
    // Check and insert under one write lock, so two people can't both become the first user...
    let user = laravel::db::transaction(async |_tx| {
        ensure_open().await?;

        if lacks_code().await? {
            invalid!(code => "This server has no SIGN_UP_CODE yet.");
        }
        if let Some(code) = first_code().await?
            && !matches(form.code.as_deref().unwrap_or_default(), &code)
        {
            invalid!(code => "That isn't the code.");
        }

        spaces::create_account(NewAccount {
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

/// The code the first person needs. Nobody after them does.
async fn first_code() -> laravel::Result<Option<String>> {
    let code = laravel::config().section::<Registration>().code.clone();

    match code.filter(|code| !code.trim().is_empty()) {
        Some(code) if User::query().count().await? == 0 => Ok(Some(code)),
        _ => Ok(None),
    }
}

/// Whether a stranger could take this install. An `https` address is one that others can usually reach,
/// and whoever signs up first there gets everything, so it needs a code. Nothing changes once someone has.
async fn lacks_code() -> laravel::Result<bool> {
    let is_public = laravel::config().app.url.trim().to_lowercase().starts_with("https://");

    Ok(is_public && User::query().count().await? == 0 && first_code().await?.is_none())
}

fn matches(given: &str, code: &str) -> bool {
    given.trim().as_bytes().ct_eq(code.trim().as_bytes()).into()
}

/// Say in the log that anyone could take this install, if nothing prevents it.
pub async fn warn_if_unclaimed() -> laravel::Result<()> {
    if lacks_code().await? {
        tracing::warn!("nobody can sign up yet. Set SIGN_UP_CODE to something long that only you know, and restart.");
    } else if User::query().count().await? == 0 && first_code().await?.is_none() {
        tracing::warn!(
            "nobody has signed up yet, and whoever does first owns this install. If others can reach it, set \
             SIGN_UP_CODE."
        );
    }

    Ok(())
}

async fn ensure_open() -> laravel::Result<()> {
    laravel::abort_unless(is_open().await?, 404)
}
