use laravel::prelude::*;

use crate::actions::models;
use crate::http::handlers::model_connections;
use crate::models::{ModelConnection, ModelConnectionPolicy, User};

/// Try a saved key again, and pick up any models the provider has added.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    mut model_connection: ModelConnection,
) -> laravel::Result<Redirect> {
    user.authorize(ModelConnectionPolicy::manage, &model_connection).await?;

    let access = models::read_edit(&model_connection, model_connection.address.as_deref(), None).await?;
    let connected = model_connections::connect(access).await?;

    models::refresh(&mut model_connection, connected.models).await?;

    Ok(redirect!(model_connections::index))
}
