use std::time::Duration;

use axum::Extension;
use laravel::http::sse::{Event, EventStream};
use laravel::prelude::*;
use tokio::time::timeout;

use crate::actions::guests::Visit;
use crate::services::feed::FeedEvent;
use crate::services::guest_lines;

/// How long before a page has to connect again.
const LIFETIME: Duration = Duration::from_mins(5);

/// Tell a guest's open page when to read again what it shows. It says so once more when they may not be here any
/// more, and then ends.
pub async fn show(Extension(visit): Extension<Visit>) -> laravel::Result<EventStream> {
    let page_id = visit.page.id;
    let mut line = guest_lines::open(visit.guest.id);
    let mut events = visit.follow().await?;

    Ok(EventStream::channel(async move |sender| {
        let telling = async {
            sender.send(Event::new("feed", Json(FeedEvent::Connected))).await?;

            while let Some(event) = events.next().await? {
                sender.send(Event::new("feed", Json(event))).await?;
            }

            sender
                .send(Event::new("feed", Json(FeedEvent::GuestsChanged { page_id })))
                .await
        };

        // Around all of it, because a page that reads nothing would hold up what's sent for ever...
        match line.hold(timeout(LIFETIME, telling)).await {
            Some(Ok(told)) => told,
            _ => Ok(()),
        }
    }))
}
