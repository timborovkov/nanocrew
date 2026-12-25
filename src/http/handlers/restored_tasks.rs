use laravel::prelude::*;

use super::tasks::refusal;
use crate::actions::tasks;
use crate::models::{Task, TaskPolicy, User};

/// Bring back a deleted task. Anyone who works from the board may undo that.
pub async fn store(Authenticated(user): Authenticated<User>, task: Task) -> laravel::Result<Redirect> {
    user.authorize(TaskPolicy::view, &task).await?;

    tasks::restore(&task, &user).await?.map_err(refusal)?;

    Ok(Redirect::back())
}
