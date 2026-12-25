use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;

use crate::actions::devices::Login;
use crate::actions::voice;
use crate::http::handlers::model_choices::{ModelChoice, read};
use crate::models::{Listens, Provider, User};
use crate::services::voice::listen::can_listen;

/// Only what changed is sent.
#[laravel::input]
#[validate(authenticated)]
pub struct VoiceSettings {
    pub listens: Option<Listens>,
    pub sends_at_once: Option<bool>,
}

/// Who listens is in the shared props, because the message box shows it too.
pub async fn show(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    Ok(inertia::render(
        "Settings/Voice",
        // Asks OpenRouter, so only once the list opens...
        props! { modelGroups => inertia::optional(async move || voice::groups(user.id).await) },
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

    Ok(redirect!(show))
}

/// Pick the model that listens.
pub async fn model(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(input): Valid<ModelChoice>,
) -> laravel::Result<Redirect> {
    let picked = read(&user, input).await?;

    if picked
        .as_ref()
        .is_some_and(|(connection, _)| !can_listen(connection.provider))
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

    Ok(redirect!(show))
}
