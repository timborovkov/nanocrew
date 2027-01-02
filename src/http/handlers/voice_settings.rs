use axum::http::HeaderMap;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::{Sometimes, invalid};

use crate::actions::devices::Login;
use crate::actions::welcome::Step;
use crate::actions::{audit, live_voice, voice};
use crate::http::handlers::model_choices::{ModelChoice, read};
use crate::http::handlers::welcome;
use crate::models::{Did, Listens, Provider, Speaks, User};
use crate::services::voice::Part;

/// Only what changed is sent.
#[laravel::input]
#[validate(authenticated)]
pub struct VoiceSettings {
    pub listens: Option<Listens>,
    pub sends_at_once: Option<bool>,
    pub speaks: Option<Speaks>,
    /// One of the model that speaks now, or null for its usual one.
    #[validate(max_length(200))]
    pub speaker_voice: Sometimes<Option<String>>,
    /// One of the device's own, by its name.
    #[validate(max_length(200))]
    pub device_voice: Sometimes<Option<String>>,
}

/// Who listens is in the shared props, because the message box shows it too.
pub async fn show(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let (listener, speaker, talker) = (user.clone(), user.clone(), user.clone());

    Ok(inertia::render(
        "Settings/Voice",
        // Asks OpenRouter, so only once the list opens...
        props! {
            modelGroups => inertia::optional(async move || voice::groups(Part::Listen, listener.id).await),
            speakerGroups => inertia::optional(async move || voice::groups(Part::Speak, speaker.id).await),
            liveGroups => inertia::optional(async move || live_voice::choices(talker.id).await),
            voices => inertia::optional(async move || voice::voices(&user).await),
        },
    ))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(input): Valid<VoiceSettings>,
) -> laravel::Result<Redirect> {
    let login = Login::of(&session);

    if let Some(listens) = input.listens {
        voice::listen_with(&user, &login, listens).await?;
    }

    if let Some(sends) = input.sends_at_once {
        voice::send_at_once(&user, &login, sends).await?;
    }

    if let Some(speaks) = input.speaks {
        voice::speak_with(&user, &login, speaks).await?;
    }

    if let Some(voice) = input.speaker_voice.present()
        && !voice::pick_voice(&user, &login, voice.clone()).await?
    {
        invalid!(speaker_voice => "Nothing you connected can speak any more.");
    }

    if let Some(voice) = input.device_voice.present() {
        voice::pick_device_voice(&user, &login, voice.clone()).await?;
    }

    Ok(redirect!(show))
}

/// Pick the model that listens.
pub async fn model(
    Authenticated(user): Authenticated<User>,
    session: Session,
    headers: HeaderMap,
    Valid(input): Valid<ModelChoice>,
) -> laravel::Result<Redirect> {
    let picked = read(&user, input).await?;

    if picked
        .as_ref()
        .is_some_and(|(connection, _)| !Part::Listen.can(connection.provider))
    {
        invalid!(model => "This one can't listen.");
    }

    if picked
        .as_ref()
        .is_some_and(|(connection, id)| connection.provider == Provider::OpenRouter && id.contains(':'))
    {
        invalid!(model => "Free and batch models can't listen here. Free ones may train on your voice, and batch ones answer hours later.");
    }

    let picked = picked.map(|(connection, id)| (connection.id, id));
    voice::pick(&user, &Login::of(&session), picked).await?;

    audit::by(&user, Did::ModelPicked)
        .detail("model that listens")
        .save()
        .await?;

    Ok(back(&headers))
}

/// Pick the model that reads aloud.
pub async fn speaker(
    Authenticated(user): Authenticated<User>,
    session: Session,
    headers: HeaderMap,
    Valid(input): Valid<ModelChoice>,
) -> laravel::Result<Redirect> {
    let picked = read(&user, input).await?;

    if let Some((connection, id)) = &picked {
        if connection.provider == Provider::OpenAi {
            invalid!(model => "OpenAI’s own speaking models end on 6 January 2027. Pick another one.");
        }

        if !Part::Speak.can(connection.provider) {
            invalid!(model => "This one can't speak.");
        }

        if connection.provider == Provider::OpenRouter && id.contains(':') {
            invalid!(model => "Free and batch models can't speak here. Free ones may train on the text, and batch ones answer hours later.");
        }
    }

    let picked = picked.as_ref().map(|(connection, id)| (connection, id.clone()));
    voice::pick_speaker(&user, &Login::of(&session), picked).await?;

    audit::by(&user, Did::ModelPicked)
        .detail("model that speaks")
        .save()
        .await?;

    Ok(back(&headers))
}

/// Pick the model that talks in a voice chat, or none.
pub async fn live(
    Authenticated(user): Authenticated<User>,
    session: Session,
    headers: HeaderMap,
    Valid(input): Valid<ModelChoice>,
) -> laravel::Result<Redirect> {
    let picked = read(&user, input).await?;

    if picked
        .as_ref()
        .is_some_and(|(connection, id)| !live_voice::can(connection.provider) || live_voice::name_of(id).is_none())
    {
        invalid!(model => "This one can't talk.");
    }

    let picked = picked.map(|(connection, id)| (connection.id, id));
    live_voice::pick(&user, &Login::of(&session), picked).await?;

    audit::by(&user, Did::ModelPicked)
        .detail("model for live talks")
        .save()
        .await?;

    Ok(back(&headers))
}

/// The page the model was picked on: this one, or the welcome.
fn back(headers: &HeaderMap) -> Redirect {
    welcome::back_from(headers, Step::Defaults, redirect!(show))
}
