use laravel::prelude::*;
use laravel::session::Session;
use serde_json::{Value, json};

use crate::actions::devices::Login;
use crate::actions::routines::{self, Author, Change, Door};
use crate::models::{Routine, RoutinePolicy, User};

/// Let GitHub start a routine, or make a new secret for that.
///
/// The secret is in this answer and nowhere else, like a webhook's key.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    routine: Routine,
    session: Session,
) -> laravel::Result<Json<Value>> {
    user.authorize(RoutinePolicy::work, &routine).await?;

    let opened = routines::make_key(&routine, &user, &Login::of(&session), Door::Github).await?;

    Ok(Json(json!({ "key": opened.key, "version": opened.version })))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, routine: Routine) -> laravel::Result<Redirect> {
    user.authorize(RoutinePolicy::work, &routine).await?;

    let off = Change {
        github: Some(Vec::new()),
        ..Change::default()
    };
    routines::change(&routine, &user, &off, Author::Owner).await?;

    Ok(Redirect::back())
}
