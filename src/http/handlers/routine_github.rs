use laravel::prelude::*;
use laravel::session::Session;
use serde_json::{Value, json};

use crate::actions::audit;
use crate::actions::devices::Login;
use crate::actions::routines::{self, Author, Change, Door};
use crate::models::{About, Did, Nano, Routine, RoutinePolicy, User};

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

    audit::by(&user, Did::GithubConnected)
        .on(&Nano::find_or_fail(routine.nano_id).await?)
        .about(About::Routine, routine.id)
        .save()
        .await?;

    Ok(Json(json!({ "key": opened.key, "version": opened.version })))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, routine: Routine) -> laravel::Result<Redirect> {
    user.authorize(RoutinePolicy::work, &routine).await?;

    let off = Change {
        github: Some(Vec::new()),
        ..Change::default()
    };
    routines::change(&routine, &user, &off, Author::Owner).await?;

    audit::by(&user, Did::GithubDisconnected)
        .on(&Nano::find_or_fail(routine.nano_id).await?)
        .about(About::Routine, routine.id)
        .save()
        .await?;

    Ok(Redirect::back())
}
