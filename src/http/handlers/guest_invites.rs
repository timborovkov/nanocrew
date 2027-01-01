use laravel::inertia::{self, Page as View, props};
use laravel::prelude::*;
use laravel::session::Session;

use super::guest_pages::address;
use crate::actions::{guests, invites};

/// Where a session keeps which link someone opened, until they say what they're called. Only the hash, which
/// doesn't open anything.
const OPENED: &str = "guest-link";

#[laravel::input]
#[validate(anyone)]
pub struct OpenGuestLink {
    #[validate(required, max_length(100))]
    pub token: String,
}

/// What was shared with whoever opened the link. The page sends the token itself, because it's in a part of the
/// address that never leaves the browser.
///
/// A link that doesn't work looks the same whatever the reason, also if there's no such artifact.
pub async fn show(Params(page_id): Params<u64>, session: Session) -> laravel::Result<View> {
    let offer = match opened(&session, page_id) {
        Some(opened) => guests::offer(page_id, &opened).await?,
        None => None,
    };

    Ok(inertia::render("Guests/Join", props! { pageId => page_id, offer }))
}

pub async fn store(
    Params(page_id): Params<u64>,
    session: Session,
    Valid(input): Valid<OpenGuestLink>,
) -> laravel::Result<Redirect> {
    session.put(OPENED, (page_id, invites::hash(&input.token)));

    Ok(Redirect::to(format!("{}/join", address(page_id))))
}

/// The link to this artifact that this browser opened.
pub fn opened(session: &Session, page_id: u64) -> Option<String> {
    session
        .get::<(u64, String)>(OPENED)
        .filter(|(id, _)| *id == page_id)
        .map(|(_, token_hash)| token_hash)
}

pub fn forget(session: &Session) {
    session.forget(OPENED);
}
