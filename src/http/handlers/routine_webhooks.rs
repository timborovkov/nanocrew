use laravel::prelude::*;
use laravel::session::Session;
use serde_json::{Value, json};

use crate::actions::audit;
use crate::actions::devices::Login;
use crate::actions::routines::{self, Author, Change, Door};
use crate::models::{About, Did, Nano, Routine, RoutinePolicy, User};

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

    audit::by(&user, Did::WebhookMade)
        .on(&Nano::find_or_fail(routine.nano_id).await?)
        .about(About::Routine, routine.id)
        .save()
        .await?;

    Ok(Json(json!({ "key": opened.key, "version": opened.version })))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, routine: Routine) -> laravel::Result<Redirect> {
    user.authorize(RoutinePolicy::work, &routine).await?;

    let off = Change {
        webhook: Some(false),
        ..Change::default()
    };
    routines::change(&routine, &user, &off, Author::Owner).await?;

    audit::by(&user, Did::WebhookRemoved)
        .on(&Nano::find_or_fail(routine.nano_id).await?)
        .about(About::Routine, routine.id)
        .save()
        .await?;

    Ok(Redirect::back())
}
