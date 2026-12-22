use laravel::http::sse::{Event, EventStream};
use laravel::prelude::*;
use serde_json::json;
use tokio::sync::broadcast::error::RecvError;

use crate::models::User;
use crate::services::feed::Feed;

/// Stream the signed-in person's events. Pages read everything again whenever this connects.
pub async fn show(Authenticated(user): Authenticated<User>, feed: Inject<Feed>) -> EventStream {
    let mut events = feed.subscribe();

    EventStream::channel(async move |sender| {
        sender
            .send(Event::new("feed", Json(json!({ "type": "connected" }))))
            .await?;

        loop {
            match events.recv().await {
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
                Err(RecvError::Closed) => return Ok(()),
            }
        }
    })
}
