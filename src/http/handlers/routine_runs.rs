use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::routine_runs::{self, Start};
use crate::models::{Routine, RoutinePolicy, User};

/// Run a routine now.
pub async fn store(Authenticated(user): Authenticated<User>, routine: Routine) -> laravel::Result<Redirect> {
    user.authorize(RoutinePolicy::work, &routine).await?;

    match routine_runs::start(&routine).await? {
        Start::Started => {}
        Start::Busy => invalid!("run" => "It’s still busy with the last one."),
        Start::Alone => invalid!("run" => "Take this routine over first."),
        Start::Held(hold) => invalid!("run" => hold.reason().into_owned()),
        Start::Archived => invalid!("run" => "This nano is archived. Restore it first."),
    }

    Ok(Redirect::back())
}

/// Stop the run it's on.
pub async fn destroy(Authenticated(user): Authenticated<User>, routine: Routine) -> laravel::Result<Redirect> {
    user.authorize(RoutinePolicy::manage, &routine).await?;

    routine_runs::stop(&routine).await?;

    Ok(Redirect::back())
}
