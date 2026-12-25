//! What someone queued in a chat, which they let go on after a pause.

use laravel::prelude::*;
use laravel::session::Session;

use crate::actions::devices::Login;
use crate::actions::message_queue;
use crate::models::{ChatId, Group, GroupPolicy, Nano, NanoPolicy, User};

pub async fn nano(Authenticated(user): Authenticated<User>, nano: Nano, session: Session) -> laravel::Result<Redirect> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    message_queue::resume(ChatId::Nano(nano.id), &user, &Login::of(&session)).await?;

    Ok(Redirect::back())
}

pub async fn group(
    Authenticated(user): Authenticated<User>,
    group: Group,
    session: Session,
) -> laravel::Result<Redirect> {
    user.authorize(GroupPolicy::manage, &group).await?;

    message_queue::resume(ChatId::Group(group.id), &user, &Login::of(&session)).await?;

    Ok(Redirect::back())
}
