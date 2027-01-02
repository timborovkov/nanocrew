use laravel::prelude::*;
use laravel::session::Session;

use crate::actions::audit;
use crate::actions::devices::Login;
use crate::actions::routines;
use crate::models::{About, Did, Nano, Routine, RoutinePolicy, User};

/// Take over someone else's routine.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    routine: Routine,
    session: Session,
) -> laravel::Result<Redirect> {
    user.authorize(RoutinePolicy::manage, &routine).await?;

    Login::of(&session)
        .transaction(async || routines::take_over(&routine, &user).await)
        .await?;

    audit::by(&user, Did::RoutineTakenOver)
        .on(&Nano::find_or_fail(routine.nano_id).await?)
        .about(About::Routine, routine.id)
        .save()
        .await?;

    Ok(Redirect::back())
}
