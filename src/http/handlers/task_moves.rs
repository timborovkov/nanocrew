use laravel::prelude::*;

use super::tasks::refusal;
use crate::actions::tasks;
use crate::models::{Task, TaskChange, TaskPart, TaskPolicy, User};

/// Undo a move. Anyone who works from the board may.
pub async fn destroy(Authenticated(user): Authenticated<User>, task_change: TaskChange) -> laravel::Result<Redirect> {
    let task = Task::find_or_fail(task_change.task_id).await?;
    user.authorize(TaskPolicy::view, &task).await?;

    if task_change.part != TaskPart::Status {
        return Err(laravel::abort(404));
    }

    tasks::take_back(&task_change, &user).await?.map_err(refusal)?;

    Ok(Redirect::back())
}
