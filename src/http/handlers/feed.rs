use std::time::Duration;

use laravel::http::sse::{Event, EventStream};
use laravel::prelude::*;
use laravel::session::Session;
use tokio::time::{Instant, timeout_at};

use crate::actions::devices;
use crate::models::User;
use crate::services::feed::{Additions, Feed, FeedEvent};

/// How long before a page has to connect again, which checks that it's still signed in.
const LIFETIME: Duration = Duration::from_mins(5);

#[laravel::query]
pub struct Listening {
    /// Whether the page puts drafts together from what's added to them. One from before an update can't.
    #[default]
    additions: bool,
}

/// Stream the signed-in person's events. Pages read everything again whenever this connects.
pub async fn show(
    user: Option<Authenticated<User>>,
    session: Session,
    feed: Inject<Feed>,
    Query(listening): Query<Listening>,
) -> laravel::Result<EventStream> {
    let Some(Authenticated(user)) = user else {
        return Err(laravel::abort(401));
    };

    stream(user, devices::current(&session), &feed, listening.additions).await
}

/// The same, until they're logged out on that device.
pub async fn stream(user: User, device_id: Option<u64>, feed: &Feed, additions: bool) -> laravel::Result<EventStream> {
    let mut events = feed.follow(&user).await?;
    let mut additions = additions.then(Additions::default);
    let deadline = Instant::now() + LIFETIME;

    Ok(EventStream::channel(async move |sender| {
        sender.send(Event::new("feed", Json(FeedEvent::Connected))).await?;

        let pass_on = async {
            while let Ok(event) = timeout_at(deadline, events.next()).await {
                let Some(event) = event? else {
                    break;
                };

                let event = match &mut additions {
                    Some(additions) => additions.shorten(event)?,
                    None => event,
                };

                sender.send(Event::new("feed", Json(event))).await?;
            }

            Ok(())
        };

        tokio::select! {
            // First, so nothing more is passed on...
            biased;
            ended = devices::until_logged_out(&user, device_id) => ended,
            ended = pass_on => ended,
        }
    }))
}
