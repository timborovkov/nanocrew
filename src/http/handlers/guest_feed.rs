use std::time::Duration;

use axum::Extension;
use laravel::http::sse::{Event, EventStream};
use laravel::prelude::*;
use tokio::time::{Instant, timeout_at};

use crate::actions::guests::Visit;
use crate::services::feed::FeedEvent;

/// How long before a page has to connect again.
const LIFETIME: Duration = Duration::from_mins(5);

/// Tell a guest's open page when to read again what it shows. It says so once more when they may not be here any
/// more, and then ends.
pub async fn show(Extension(visit): Extension<Visit>) -> laravel::Result<EventStream> {
    let page_id = visit.page.id;
    let mut events = visit.follow().await?;
    let deadline = Instant::now() + LIFETIME;

    Ok(EventStream::channel(async move |sender| {
        sender.send(Event::new("feed", Json(FeedEvent::Connected))).await?;

        while let Ok(event) = timeout_at(deadline, events.next()).await {
            let Some(event) = event? else {
                sender
                    .send(Event::new("feed", Json(FeedEvent::GuestsChanged { page_id })))
                    .await?;
                break;
            };

            sender.send(Event::new("feed", Json(event))).await?;
        }

        Ok(())
    }))
}
