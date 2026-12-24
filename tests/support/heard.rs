//! What open pages hear, without waiting to see whether more comes.

use std::time::Duration;

use app::models::User;
use app::services::feed::{Audience, Feed, FeedEvent, Following};

/// For something that must happen, however busy the machine is.
pub const IN_TIME: Duration = Duration::from_mins(1);

/// What a page hears next, when there must be something.
pub async fn next(events: &mut Following) -> laravel::Result<FeedEvent> {
    let event = tokio::time::timeout(IN_TIME, events.next()).await.expect("an event");

    Ok(event?.expect("an open feed"))
}

/// Everything from the feed that this person's page hasn't read yet. They hear things in order, so it's
/// all there once something sent just now arrives. The starts of computers come after that.
pub async fn so_far(person: &User, events: &mut Following) -> laravel::Result<Vec<FeedEvent>> {
    let mut heard = Vec::new();
    laravel::resolve::<Feed>().await?.publish(
        Audience::Person(person.into()),
        FeedEvent::PageChanged { page_id: u64::MAX },
    );

    loop {
        match next(events).await? {
            FeedEvent::PageChanged { page_id: u64::MAX } => return Ok(heard),
            event => heard.push(event),
        }
    }
}
