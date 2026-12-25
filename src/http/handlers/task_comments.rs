use laravel::prelude::*;

use super::tasks::refusal;
use crate::actions::tasks;
use crate::models::{Task, TaskComment, TaskCommentPolicy, TaskPolicy, User};

#[laravel::input]
#[validate(authorize(TaskPolicy::view, route))]
pub struct NewComment {
    pub text: Option<String>,
    /// Made up by the page. Sending the same again adds nothing.
    #[validate(max_length(64))]
    pub key: Option<String>,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    task: Task,
    Valid(input): Valid<NewComment>,
) -> laravel::Result<Redirect> {
    tasks::comment(&task, &user, &input.text.unwrap_or_default(), input.key.as_deref())
        .await?
        .map_err(refusal)?;

    Ok(Redirect::back())
}

pub async fn destroy(Authenticated(user): Authenticated<User>, task_comment: TaskComment) -> laravel::Result<Redirect> {
    user.authorize(TaskCommentPolicy::delete, &task_comment).await?;

    tasks::remove_comment(task_comment).await?;

    Ok(Redirect::back())
}
