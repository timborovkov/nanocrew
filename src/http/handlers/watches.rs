use std::time::Duration;

use laravel::http::sse::{Event, EventStream};
use laravel::prelude::*;

use crate::models::{ChatId, Group, GroupPolicy, Nano, NanoPolicy, User};
use crate::services::watchers::Watchers;

/// How long before a page has to say again that it's looking.
const LIFETIME: Duration = Duration::from_mins(5);

pub async fn nano(user: Option<Authenticated<User>>, nano: Nano) -> laravel::Result<EventStream> {
    let Some(Authenticated(user)) = user else {
        return Err(laravel::abort(401));
    };

    user.authorize(NanoPolicy::manage, &nano).await?;

    watch(ChatId::Nano(nano.id)).await
}

pub async fn group(user: Option<Authenticated<User>>, group: Group) -> laravel::Result<EventStream> {
    let Some(Authenticated(user)) = user else {
        return Err(laravel::abort(401));
    };

    user.authorize(GroupPolicy::manage, &group).await?;

    watch(ChatId::Group(group.id)).await
}

/// Held open while a chat is in front of its owner, so nothing notifies them about it.
async fn watch(chat: ChatId) -> laravel::Result<EventStream> {
    let watching = laravel::resolve::<Watchers>().await?.watch(chat);

    Ok(EventStream::channel(async move |sender| {
        // Dropped when the page goes away, which ends it...
        let _watching = watching;
        sender.send(Event::new("watching", Json(()))).await?;
        tokio::time::sleep(LIFETIME).await;

        Ok(())
    }))
}
