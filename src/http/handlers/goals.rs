use laravel::prelude::*;

use crate::actions::{self, runs};
use crate::models::{Goal, GoalPolicy, Nano, Room, User};

/// Stop what a nano is doing, and leave what it keeps at until its person lets it go on.
pub async fn pause(Authenticated(user): Authenticated<User>, goal: Goal) -> laravel::Result<Redirect> {
    user.authorize(GoalPolicy::manage, &goal).await?;

    runs::stop(&Nano::find_or_fail(goal.nano_id).await?, Room::MAIN, &goal).await?;

    Ok(Redirect::back())
}

pub async fn resume(Authenticated(user): Authenticated<User>, goal: Goal) -> laravel::Result<Redirect> {
    user.authorize(GoalPolicy::manage, &goal).await?;

    actions::goals::resume(goal.id).await?;

    Ok(Redirect::back())
}

pub async fn destroy(Authenticated(user): Authenticated<User>, goal: Goal) -> laravel::Result<Redirect> {
    user.authorize(GoalPolicy::manage, &goal).await?;

    actions::goals::end(goal.id).await?;

    Ok(Redirect::back())
}
