//! What someone queued in a chat, which they let go on after a pause.

use laravel::prelude::*;

use crate::actions::message_queue;
use crate::models::{ChatId, Group, GroupPolicy, Nano, NanoPolicy, User};

pub async fn nano(Authenticated(user): Authenticated<User>, nano: Nano) -> laravel::Result<Redirect> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    message_queue::resume(ChatId::Nano(nano.id), &user).await?;

    Ok(Redirect::back())
}

pub async fn group(Authenticated(user): Authenticated<User>, group: Group) -> laravel::Result<Redirect> {
    user.authorize(GroupPolicy::manage, &group).await?;

    message_queue::resume(ChatId::Group(group.id), &user).await?;

    Ok(Redirect::back())
}
