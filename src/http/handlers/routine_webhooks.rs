use laravel::prelude::*;
use laravel::session::Session;
use serde_json::{Value, json};

use crate::actions::devices::Login;
use crate::actions::routines::{self, Author, Change, Door};
use crate::models::{Routine, RoutinePolicy, User};

/// Give a routine a webhook, or a new key for the one it has.
///
/// The key is in this answer and nowhere else. A redirect would have to leave it in the session.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    routine: Routine,
    session: Session,
) -> laravel::Result<Json<Value>> {
    user.authorize(RoutinePolicy::work, &routine).await?;

    let opened = routines::make_key(&routine, &user, &Login::of(&session), Door::Webhook).await?;

    Ok(Json(json!({ "key": opened.key, "version": opened.version })))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, routine: Routine) -> laravel::Result<Redirect> {
    user.authorize(RoutinePolicy::work, &routine).await?;

    let off = Change {
        webhook: Some(false),
        ..Change::default()
    };
    routines::change(&routine, &user, &off, Author::Owner).await?;

    Ok(Redirect::back())
}
