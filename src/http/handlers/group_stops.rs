use laravel::prelude::*;

use crate::actions::runs;
use crate::models::{Group, GroupPolicy, User};

/// Stop what everyone in a group is doing for it.
pub async fn store(Authenticated(user): Authenticated<User>, group: Group) -> laravel::Result<Redirect> {
    user.authorize(GroupPolicy::manage, &group).await?;

    runs::stop_group(&group, &user).await?;

    Ok(Redirect::back())
}
