use std::time::Duration;

use laravel::http::sse::{Event, EventStream};
use laravel::prelude::*;
use laravel::session::Session;
use tokio::time::timeout;

use crate::actions::devices;
use crate::models::{ChatId, Group, GroupPolicy, Nano, NanoPolicy, User};
use crate::services::watchers::Watchers;

/// How long before a page has to say again that it's looking.
const LIFETIME: Duration = Duration::from_mins(5);

pub async fn nano(user: Option<Authenticated<User>>, session: Session, nano: Nano) -> laravel::Result<EventStream> {
    let Some(Authenticated(user)) = user else {
        return Err(laravel::abort(401));
    };

    user.authorize(NanoPolicy::manage, &nano).await?;

    watch(user, &session, ChatId::Nano(nano.id)).await
}

pub async fn group(user: Option<Authenticated<User>>, session: Session, group: Group) -> laravel::Result<EventStream> {
    let Some(Authenticated(user)) = user else {
        return Err(laravel::abort(401));
    };

    user.authorize(GroupPolicy::manage, &group).await?;

    watch(user, &session, ChatId::Group(group.id)).await
}

/// Held open while a chat is in front of someone, so nothing notifies them about it.
async fn watch(user: User, session: &Session, chat: ChatId) -> laravel::Result<EventStream> {
    let watching = laravel::resolve::<Watchers>().await?.watch(&user, chat);
    let device_id = devices::current(session);

    Ok(EventStream::channel(async move |sender| {
        // Dropped when the page goes away, which ends it...
        let _watching = watching;
        sender.send(Event::new("watching", Json(()))).await?;

        timeout(LIFETIME, devices::until_logged_out(&user, device_id))
            .await
            .unwrap_or(Ok(()))
    }))
}
