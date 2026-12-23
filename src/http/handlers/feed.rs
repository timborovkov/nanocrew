use std::time::Duration;

use laravel::http::sse::{Event, EventStream};
use laravel::prelude::*;
use tokio::time::{Instant, timeout_at};

use crate::models::User;
use crate::services::feed::{Feed, FeedEvent};

/// How long before a page has to connect again, which checks that it's still signed in.
const LIFETIME: Duration = Duration::from_mins(5);

/// Stream the signed-in person's events. Pages read everything again whenever this connects.
pub async fn show(user: Option<Authenticated<User>>, feed: Inject<Feed>) -> laravel::Result<EventStream> {
    let Some(Authenticated(user)) = user else {
        return Err(laravel::abort(401));
    };

    let mut events = feed.follow(&user).await?;
    let deadline = Instant::now() + LIFETIME;

    Ok(EventStream::channel(async move |sender| {
        sender.send(Event::new("feed", Json(FeedEvent::Connected))).await?;

        while let Ok(event) = timeout_at(deadline, events.next()).await {
            let Some(event) = event? else {
                break;
            };

            sender.send(Event::new("feed", Json(event))).await?;
        }

        Ok(())
    }))
}
