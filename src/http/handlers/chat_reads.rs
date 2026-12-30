//! A page says that it got what's new in the chat in front of someone.

use laravel::http::StatusCode;
use laravel::prelude::*;

use crate::actions::chat_reads;
use crate::models::{ChatId, Group, GroupPolicy, Nano, NanoPolicy, User};

pub async fn nano(Authenticated(user): Authenticated<User>, nano: Nano) -> laravel::Result<StatusCode> {
    user.authorize(NanoPolicy::manage, &nano).await?;
    chat_reads::read(ChatId::Nano(nano.id), nano.space_id, &user).await?;

    Ok(StatusCode::NO_CONTENT)
}

pub async fn group(Authenticated(user): Authenticated<User>, group: Group) -> laravel::Result<StatusCode> {
    user.authorize(GroupPolicy::manage, &group).await?;
    chat_reads::read(ChatId::Group(group.id), group.space_id, &user).await?;

    Ok(StatusCode::NO_CONTENT)
}
