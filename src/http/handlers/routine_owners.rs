use laravel::prelude::*;
use laravel::session::Session;

use crate::actions::devices::Login;
use crate::actions::routines;
use crate::models::{Routine, RoutinePolicy, User};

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

    Ok(Redirect::back())
}
