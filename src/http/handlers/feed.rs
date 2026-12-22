use std::time::Duration;

use laravel::http::sse::{Event, EventStream};
use laravel::prelude::*;
use serde_json::json;
use tokio::sync::broadcast::error::RecvError;
use tokio::time::{Instant, timeout_at};

use crate::models::User;
use crate::services::feed::Feed;

/// How long before a page has to connect again, which checks that it's still signed in.
const LIFETIME: Duration = Duration::from_mins(5);

/// Stream the signed-in person's events. Pages read everything again whenever this connects.
pub async fn show(user: Option<Authenticated<User>>, feed: Inject<Feed>) -> laravel::Result<EventStream> {
    let Some(Authenticated(user)) = user else {
        return Err(laravel::abort(401));
    };

    let mut events = feed.subscribe();
    let deadline = Instant::now() + LIFETIME;

    Ok(EventStream::channel(async move |sender| {
        sender
            .send(Event::new("feed", Json(json!({ "type": "connected" }))))
            .await?;

        while let Ok(event) = timeout_at(deadline, events.recv()).await {
            match event {
                Ok(envelope) if envelope.user_id == user.id => {
                    sender.send(Event::new("feed", Json(envelope.event))).await?;
                }
                Ok(_) => {}
                // This tab fell behind and missed some, so have it start over...
                Err(RecvError::Lagged(_)) => {
                    sender
                        .send(Event::new("feed", Json(json!({ "type": "connected" }))))
                        .await?;
                }
                Err(RecvError::Closed) => break,
            }
        }

        Ok(())
    }))
}
