use std::time::Duration;

use laravel::http::sse::{Event, EventStream};
use laravel::prelude::*;
use serde_json::json;
use tokio::sync::broadcast::error::RecvError;
use tokio::time::{Instant, timeout_at};

use crate::actions::computers;
use crate::models::User;
use crate::services::feed::{Feed, FeedEvent};
use crate::services::sandbox::Sandbox;

/// How long before a page has to connect again, which checks that it's still signed in.
const LIFETIME: Duration = Duration::from_mins(5);

enum News {
    Event(FeedEvent),
    /// The name of a computer that's starting, or done with it.
    Computer(String),
}

/// Stream the signed-in person's events. Pages read everything again whenever this connects.
pub async fn show(
    user: Option<Authenticated<User>>,
    feed: Inject<Feed>,
    sandbox: Inject<Sandbox>,
) -> laravel::Result<EventStream> {
    let Some(Authenticated(user)) = user else {
        return Err(laravel::abort(401));
    };

    let mut events = feed.subscribe();
    let mut starts = sandbox.starts();
    let deadline = Instant::now() + LIFETIME;

    Ok(EventStream::channel(async move |sender| {
        sender
            .send(Event::new("feed", Json(json!({ "type": "connected" }))))
            .await?;

        let mut next = async || {
            tokio::select! {
                envelope = events.recv() => {
                    let envelope = envelope?;
                    Ok((envelope.user_id == user.id).then_some(News::Event(envelope.event)))
                }
                name = starts.recv() => Ok(Some(News::Computer(name?))),
            }
        };

        while let Ok(news) = timeout_at(deadline, next()).await {
            let event = match news {
                Ok(Some(News::Computer(name))) => Ok(computers::starting_changed(&name, user.id).await?),
                Ok(Some(News::Event(event))) => Ok(Some(event)),
                Ok(None) => Ok(None),
                Err(missed) => Err(missed),
            };

            match event {
                Ok(Some(event)) => sender.send(Event::new("feed", Json(event))).await?,
                Ok(None) => {}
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
