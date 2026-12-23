use laravel::prelude::*;

use crate::actions::routines;
use crate::models::{Routine, RoutinePolicy, User};

/// Take over someone else's routine.
pub async fn store(Authenticated(user): Authenticated<User>, routine: Routine) -> laravel::Result<Redirect> {
    user.authorize(RoutinePolicy::manage, &routine).await?;

    routines::take_over(&routine, &user).await?;

    Ok(Redirect::back())
}
