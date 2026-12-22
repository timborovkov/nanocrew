use laravel::prelude::*;
use serde_json::{Value, json};

use crate::actions::routines;
use crate::models::{Routine, RoutinePolicy, User};

/// Give a routine a webhook, or a new key for the one it has.
///
/// The key is in this answer and nowhere else. A redirect would have to leave it in the session.
pub async fn store(Authenticated(user): Authenticated<User>, routine: Routine) -> laravel::Result<Json<Value>> {
    user.authorize(RoutinePolicy::manage, &routine).await?;

    let opened = routines::open_webhook(&routine).await?;

    Ok(Json(json!({ "key": opened.key, "version": opened.version })))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, routine: Routine) -> laravel::Result<Redirect> {
    user.authorize(RoutinePolicy::manage, &routine).await?;

    routines::close_webhook(&routine).await?;

    Ok(Redirect::back())
}
