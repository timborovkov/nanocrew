use axum::http::HeaderMap;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::InvalidInput;

use crate::actions::devices::Login;
use crate::actions::welcome::Step;
use crate::actions::{audit, expiries, making_pictures, models, usage};
use crate::http::handlers::{chatgpt_sign_ins, welcome};
use crate::models::{About, Did, ModelConnection, ModelConnectionPolicy, Provider, User};
use crate::services::providers::{Access, Connected, Ends, Refusal};

#[laravel::input]
#[validate(authenticated)]
pub struct NewConnection {
    pub provider: Provider,
    #[validate(max_length(2000))]
    pub address: Option<String>,
    #[validate(max_length(500))]
    pub key: Option<String>,
    /// The day it ends, if they know.
    #[validate(max_length(20))]
    pub expires_on: Option<String>,
}

#[laravel::input]
#[validate(authorize(ModelConnectionPolicy::manage, route))]
pub struct EditConnection {
    #[validate(max_length(2000))]
    pub address: Option<String>,
    #[validate(max_length(500))]
    pub key: Option<String>,
    #[validate(max_length(20))]
    pub expires_on: Option<String>,
}

pub async fn index(
    Authenticated(user): Authenticated<User>,
    session: Session,
    request: Request,
) -> laravel::Result<Page> {
    let user_id = user.id;
    let connections = models::cards(user_id).await?;
    let reader = user.clone();

    Ok(inertia::render(
        "Settings/Models",
        props! {
            connections => connections,
            backupModel => models::backup_model(&user),
            pictureModel => making_pictures::card(&user).await?,
            specialModels => models::special_models(&user).await?,
            summaries => inertia::lazy(async move || models::summaries(&reader).await),
            chatGptReturnsHere => chatgpt_sign_ins::returns_here(&request),
            chatGptRefusal => session.get::<String>(chatgpt_sign_ins::REFUSAL),
            plans => inertia::lazy(async move || usage::plans(user_id).await),
            keys => inertia::lazy(async move || usage::limited_keys(user_id).await),
            // Asks the provider, so the page doesn't wait for it...
            allowances => inertia::defer(async move || usage::allowances(user_id).await),
            modelGroups => inertia::optional(async move || models::groups(user_id).await),
            pictureGroups => inertia::optional(async move || making_pictures::choices(user_id).await),
        },
    ))
}

const NOT_SIGNED_OUT: &str = "It's removed here, but OpenAI didn't confirm that Nanocrew is signed out. \
    To be sure, disconnect Nanocrew in ChatGPT's settings.";

pub async fn store(
    Authenticated(user): Authenticated<User>,
    session: Session,
    headers: HeaderMap,
    Valid(input): Valid<NewConnection>,
) -> laravel::Result<Redirect> {
    let key = read_key(input.key)?;
    let typed = read_end(&user, input.expires_on.as_deref())?;
    let access = models::read_access(user.id, input.provider, input.address.as_deref(), key).await?;
    let connected = connect(access).await?.or_ends(typed);

    let made = models::save(&user, &Login::of(&session), connected).await?;

    audit::by(&user, Did::ModelConnected)
        .about(About::ModelConnection, made.id)
        .detail(made.provider.label())
        .save()
        .await?;

    Ok(back(&headers))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    model_connection: ModelConnection,
    session: Session,
    headers: HeaderMap,
    Valid(input): Valid<EditConnection>,
) -> laravel::Result<Redirect> {
    if model_connection.provider == Provider::ChatGpt {
        return Err(refused(Refusal::key("Sign in with ChatGPT again instead.")));
    }

    let key = read_key(input.key)?;
    let typed = read_end(&user, input.expires_on.as_deref())?;
    let access = models::read_edit(&model_connection, input.address.as_deref(), key).await?;

    let connected = connect(access).await?.or_ends(typed);

    if !models::replace(&model_connection, &Login::of(&session), connected).await? {
        return Err(refused(Refusal::key(
            "This connection changed while you were saving. Check it and try again.",
        )));
    }

    audit::by(&user, Did::ModelConnectionChanged)
        .about(About::ModelConnection, model_connection.id)
        .detail(model_connection.provider.label())
        .save()
        .await?;

    Ok(back(&headers))
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    model_connection: ModelConnection,
    headers: HeaderMap,
) -> laravel::Result<Redirect> {
    user.authorize(ModelConnectionPolicy::manage, &model_connection).await?;

    let (id, provider) = (model_connection.id, model_connection.provider);
    let signed_out = models::remove(model_connection).await?;
    audit::by(&user, Did::ModelDisconnected)
        .about(About::ModelConnection, id)
        .detail(provider.label())
        .save()
        .await?;
    let page = back(&headers);

    Ok(if signed_out {
        page
    } else {
        page.with(chatgpt_sign_ins::REFUSAL, NOT_SIGNED_OUT)
    })
}

/// The page a form about models was on: this one, or the welcome.
pub fn back(headers: &HeaderMap) -> Redirect {
    welcome::back_from(headers, Step::Model, redirect!(index))
}

/// Nothing is saved until the provider has answered.
pub async fn connect(access: Result<Access, Refusal>) -> laravel::Result<Connected> {
    let connected = match access {
        Ok(access) => access.connect().await,
        Err(refusal) => Err(refusal),
    };

    connected.map_err(refused)
}

pub fn read_end(user: &User, day: Option<&str>) -> laravel::Result<Ends> {
    expiries::read_day(user, day).map_err(|reason| InvalidInput::new().with("expires_on", reason).into())
}

pub fn refused(Refusal { field, message, .. }: Refusal) -> laravel::Error {
    InvalidInput::new().with(field, message).into()
}

fn read_key(key: Option<String>) -> laravel::Result<Option<String>> {
    let Some(key) = key.map(|key| key.trim().to_owned()).filter(|key| !key.is_empty()) else {
        return Ok(None);
    };

    if key.chars().all(|c| c.is_ascii_graphic()) {
        Ok(Some(key))
    } else {
        Err(refused(Refusal::key("That doesn't look like a key. Copy it again.")))
    }
}
