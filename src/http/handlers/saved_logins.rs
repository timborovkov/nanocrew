use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;

use crate::actions::devices::Login;
use crate::actions::keychain::{self, Access, BadLogin, Typed};
use crate::actions::{audit, payment_cards, spaces};
use crate::models::{About, Did, SavedLogin, SavedLoginPolicy, User};

#[laravel::input]
#[validate(authenticated)]
pub struct NewLogin {
    #[validate(required, max_length(2000))]
    pub site: String,
    #[validate(max_length(500))]
    pub username: Option<String>,
    #[validate(required, max_length(1000))]
    pub password: String,
    #[validate(max_length(2000))]
    pub code_key: Option<String>,
    pub all_nanos: bool,
    #[validate(max_items(1000))]
    pub nano_ids: Vec<u64>,
    pub asks: bool,
}

#[laravel::input]
#[validate(authorize(SavedLoginPolicy::manage, route))]
pub struct EditLogin {
    #[validate(required, max_length(2000))]
    pub site: String,
    #[validate(max_length(500))]
    pub username: Option<String>,
    /// Leave out to keep the saved one.
    #[validate(max_length(1000))]
    pub password: Option<String>,
    #[validate(max_length(2000))]
    pub code_key: Option<String>,
    pub without_codes: bool,
    pub all_nanos: bool,
    #[validate(max_items(1000))]
    pub nano_ids: Vec<u64>,
    pub asks: bool,
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    Ok(inertia::render(
        "Settings/Keychain",
        props! {
            logins => keychain::cards(&user).await?,
            paymentCards => payment_cards::cards(&user).await?,
            nanos => spaces::choices(&user).await?,
        },
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(input): Valid<NewLogin>,
) -> laravel::Result<Redirect> {
    let typed = Typed {
        site: &input.site,
        username: input.username.as_deref().unwrap_or_default(),
        password: Some(&input.password),
        code_key: input.code_key.as_deref(),
        without_codes: false,
    };
    let access = Access {
        all_nanos: input.all_nanos,
        nano_ids: &input.nano_ids,
        asks: input.asks,
    };

    let page = saved(keychain::add(&user, &Login::of(&session), &typed, &access).await?)?;
    audit::by(&user, Did::LoginSaved).save().await?;

    Ok(page)
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    saved_login: SavedLogin,
    session: Session,
    Valid(input): Valid<EditLogin>,
) -> laravel::Result<Redirect> {
    let typed = Typed {
        site: &input.site,
        username: input.username.as_deref().unwrap_or_default(),
        password: input.password.as_deref(),
        code_key: input.code_key.as_deref(),
        without_codes: input.without_codes,
    };
    let access = Access {
        all_nanos: input.all_nanos,
        nano_ids: &input.nano_ids,
        asks: input.asks,
    };

    let page = saved(keychain::change(&saved_login, &Login::of(&session), &typed, &access).await?)?;
    audit::by(&user, Did::LoginChanged)
        .about(About::SavedLogin, saved_login.id)
        .save()
        .await?;

    Ok(page)
}

pub async fn destroy(Authenticated(user): Authenticated<User>, saved_login: SavedLogin) -> laravel::Result<Redirect> {
    user.authorize(SavedLoginPolicy::manage, &saved_login).await?;

    let id = saved_login.id;
    keychain::remove(saved_login).await?;

    audit::by(&user, Did::LoginDeleted)
        .about(About::SavedLogin, id)
        .save()
        .await?;

    Ok(redirect!(index))
}

fn saved(result: Result<(), BadLogin>) -> laravel::Result<Redirect> {
    match result {
        Ok(()) => Ok(redirect!(index)),
        Err(BadLogin::Site) => invalid!(site => "Enter the address of the page you sign in on, such as example.com."),
        Err(BadLogin::CodeKey) => invalid!(
            code_key => "That isn’t a key for codes. It’s the one the site shows for an authenticator app, not a code."
        ),
        Err(BadLogin::Password) => invalid!(password => "Enter the password again, because it’s for another site now."),
        Err(BadLogin::TooMany) => invalid!(site => "You have as many logins as fit here. Remove one first."),
    }
}
