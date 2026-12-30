use laravel::prelude::*;

use super::uploads::{Part, answer};
use crate::actions::shared_files;
use crate::models::{Nano, NanoPolicy, SharedFile, User};

/// A file that a nano gave whoever it works for, in its own chat.
pub async fn show(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    file: SharedFile,
    Query(part): Query<Part>,
) -> laravel::Result<Response> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    let giver = shared_files::giver_to(&file, (&user).into()).await?;
    laravel::abort_unless(giver == Some(nano.id), 404)?;

    answer(&(&file).into(), &part).await
}
