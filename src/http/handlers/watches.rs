use std::time::Duration;

use laravel::http::sse::{Event, EventStream};
use laravel::prelude::*;

use crate::models::{Nano, NanoPolicy, User};
use crate::services::watchers::Watchers;

/// How long before a page has to say again that it's looking.
const LIFETIME: Duration = Duration::from_mins(5);

/// Held open while a chat is in front of someone, so nothing notifies them about it.
pub async fn show(
    user: Option<Authenticated<User>>,
    nano: Nano,
    watchers: Inject<Watchers>,
) -> laravel::Result<EventStream> {
    let Some(Authenticated(user)) = user else {
        return Err(laravel::abort(401));
    };

    user.authorize(NanoPolicy::manage, &nano).await?;

    let watching = watchers.watch(&user, &nano);

    Ok(EventStream::channel(async move |sender| {
        // Dropped when the page goes away, which ends it...
        let _watching = watching;
        sender.send(Event::new("watching", Json(()))).await?;
        tokio::time::sleep(LIFETIME).await;

        Ok(())
    }))
}
