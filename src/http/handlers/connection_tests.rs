use axum::http::HeaderMap;
use laravel::prelude::*;

use crate::actions::{chatgpt, models};
use crate::http::handlers::model_connections;
use crate::models::{ModelConnection, ModelConnectionPolicy, Provider, User};

/// Try a saved key again, and pick up any models the provider has added.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    model_connection: ModelConnection,
    headers: HeaderMap,
) -> laravel::Result<Redirect> {
    user.authorize(ModelConnectionPolicy::manage, &model_connection).await?;

    let access = models::read_edit(&model_connection, model_connection.address.as_deref(), None).await?;
    let connected = match access {
        Ok(access) if model_connection.provider == Provider::ChatGpt => chatgpt::test(model_connection.id, access)
            .await?
            .map_err(model_connections::refused)?,
        access => model_connections::connect(access).await?,
    };

    models::refresh(&model_connection, connected.models).await?;

    Ok(model_connections::back(&headers))
}
