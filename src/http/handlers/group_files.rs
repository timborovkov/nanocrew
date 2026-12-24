use laravel::prelude::*;
use laravel::storage::FileResponse;

use crate::actions::uploads;
use crate::models::{Group, GroupMessage, GroupPolicy, SharedFile, User};

pub async fn show(
    Authenticated(user): Authenticated<User>,
    group: Group,
    file: SharedFile,
) -> laravel::Result<FileResponse> {
    user.authorize(GroupPolicy::manage, &group).await?;

    // One that waits for an answer is in no group...
    let is_here = match file.group_message_id {
        Some(id) => GroupMessage::find(id)
            .await?
            .is_some_and(|message| message.group_id == group.id),
        None => false,
    };
    laravel::abort_unless(is_here, 404)?;

    uploads::serve(&(&file).into())
}
