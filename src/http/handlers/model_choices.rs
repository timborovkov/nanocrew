use axum::http::HeaderMap;
use laravel::model::update;
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;

use crate::actions::devices::Login;
use crate::actions::{audit, making_pictures, nano_choices, special_models};
use crate::ai::chosen_model::server_model_for;
use crate::http::handlers::{approval_settings, model_connections, nanos};
use crate::models::{
    About, Did, Effort, ModelConnection, ModelConnectionPolicy, Nano, NanoPolicy, Provider, Specialty, User,
};
use crate::services::feed::Feed;
use crate::services::image_models;
use crate::services::providers::is_model_id;

/// A model from one of your connections, or neither field to go back to the default.
#[laravel::input]
#[validate(authenticated)]
pub struct ModelChoice {
    pub connection_id: Option<u64>,
    pub model: Option<String>,
}

/// Set the model someone's nanos use when they don't have their own.
pub async fn main(
    Authenticated(mut user): Authenticated<User>,
    headers: HeaderMap,
    Valid(input): Valid<ModelChoice>,
) -> laravel::Result<Redirect> {
    let (connection_id, model) = read(&user, input).await?.map(by_id).unzip();

    update!(user {
        model_connection_id: connection_id,
        model_name: model,
    })
    .await?;

    audit::by(&user, Did::ModelPicked).detail("main model").save().await?;

    Ok(model_connections::back(&headers))
}

/// How much someone's nanos think, or nothing to leave it to the model.
#[laravel::input]
#[validate(authenticated)]
pub struct EffortChoice {
    pub effort: Option<Effort>,
}

/// Set how much someone's nanos think when a nano doesn't say otherwise.
pub async fn effort(
    Authenticated(mut user): Authenticated<User>,
    Valid(input): Valid<EffortChoice>,
) -> laravel::Result<Redirect> {
    update!(user { effort: input.effort }).await?;

    Ok(redirect!(model_connections::index))
}

/// How full a chat gets before its older part is summed up, or nothing to go by the model.
#[laravel::input]
#[validate(authenticated)]
pub struct SummaryChoice {
    /// In percent of what the model can read.
    #[validate(between(20, 80))]
    pub at: Option<u32>,
}

/// Set when long chats are summed up in someone's runs.
pub async fn summaries(
    Authenticated(mut user): Authenticated<User>,
    Valid(input): Valid<SummaryChoice>,
) -> laravel::Result<Redirect> {
    update!(user { summarize_at: input.at }).await?;

    Ok(redirect!(model_connections::index))
}

/// Set the model someone's nanos go on with when theirs doesn't answer.
pub async fn backup(
    Authenticated(mut user): Authenticated<User>,
    Valid(input): Valid<ModelChoice>,
) -> laravel::Result<Redirect> {
    let (connection_id, model) = read(&user, input).await?.map(by_id).unzip();

    update!(user {
        backup_connection_id: connection_id,
        backup_model_name: model,
    })
    .await?;

    audit::by(&user, Did::ModelPicked).detail("backup model").save().await?;

    Ok(redirect!(model_connections::index))
}

/// Pick the model someone's nanos make pictures with, or none.
pub async fn pictures(
    Authenticated(mut user): Authenticated<User>,
    session: Session,
    headers: HeaderMap,
    Valid(input): Valid<ModelChoice>,
) -> laravel::Result<Redirect> {
    let picked = read(&user, input).await?;

    if let Some((connection, id)) = &picked {
        if !image_models::can(connection.provider) {
            invalid!(model => "This one can't make pictures.");
        }

        if !image_models::has_price(connection.provider, id) {
            invalid!(model => "Nanocrew doesn't know what pictures cost with this model, so your spending limit couldn't count them. Pick one from the list.");
        }

        if connection.provider == Provider::OpenRouter && id.contains(':') {
            invalid!(model => "Free and batch models can't make pictures here. Free ones may train on what they get, and batch ones answer hours later.");
        }
    }

    making_pictures::pick(&mut user, &Login::of(&session), picked.map(by_id)).await?;

    audit::by(&user, Did::ModelPicked)
        .detail("model for pictures")
        .save()
        .await?;

    Ok(model_connections::back(&headers))
}

/// Set the model that does one kind of work for someone, whichever nano it's from.
pub async fn special(
    Authenticated(user): Authenticated<User>,
    Params(specialty): Params<Specialty>,
    Valid(input): Valid<ModelChoice>,
) -> laravel::Result<Redirect> {
    let model = read(&user, input).await?.map(by_id);
    special_models::set(&user, specialty, model).await?;

    audit::by(&user, Did::ModelPicked)
        .detail("model for special work")
        .save()
        .await?;

    Ok(redirect!(model_connections::index))
}

/// Set the model that checks actions on Auto. The server's own goes by its name, without a
/// connection, because neither field means the model the nano works with.
pub async fn approvals(
    Authenticated(mut user): Authenticated<User>,
    feed: Inject<Feed>,
    Valid(input): Valid<ModelChoice>,
) -> laravel::Result<Redirect> {
    let (connection_id, model) = match (input.connection_id, &input.model) {
        (None, Some(model)) if server_model_for(&user).await?.as_ref() == Some(model) => (None, Some(model.clone())),
        (None, Some(_)) => invalid!(model => "The server doesn't have this model any more."),
        _ => read(&user, input).await?.map(by_id).unzip(),
    };

    update!(user {
        approval_connection_id: connection_id,
        approval_model_name: model,
    })
    .await?;
    feed.person_changed(&user);

    audit::by(&user, Did::ModelPicked)
        .detail("model that checks calls")
        .save()
        .await?;

    Ok(redirect!(approval_settings::index))
}

/// Give one nano its own model, for whoever picks it.
pub async fn nano(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    feed: Inject<Feed>,
    Valid(input): Valid<ModelChoice>,
) -> laravel::Result<Redirect> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    let model = read(&user, input).await?.map(by_id);
    nano_choices::set_model(&nano, &user, model).await?;
    feed.changed(&nano);

    audit::by(&user, Did::ModelPicked)
        .about(About::Nano, nano.id)
        .save()
        .await?;

    Ok(redirect!(nanos::show, &nano))
}

/// The connection and model they picked, if it's one of theirs.
pub async fn read(user: &User, input: ModelChoice) -> laravel::Result<Option<(ModelConnection, String)>> {
    let Some(connection_id) = input.connection_id else {
        return Ok(None);
    };

    let connection = ModelConnection::find_or_fail(connection_id).await?;
    user.authorize(ModelConnectionPolicy::manage, &connection).await?;

    let model = input.model.unwrap_or_default().trim().to_owned();

    if !is_model_id(&model) {
        invalid!(model => "That doesn't look like a model ID.");
    }

    Ok(Some((connection, model)))
}

fn by_id((connection, model): (ModelConnection, String)) -> (u64, String) {
    (connection.id, model)
}
