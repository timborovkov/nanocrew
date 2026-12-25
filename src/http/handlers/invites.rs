use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::session::Session;

use crate::actions::{invites, spaces};
use crate::http::handlers::{nanos, sso_logins};
use crate::models::User;

/// Where a session keeps which invite someone opened, so they can log in before they answer it. Only
/// the hash, which doesn't open anything.
const OPENED: &str = "invite";

#[laravel::input]
#[validate(anyone)]
pub struct OpenInvite {
    #[validate(required, max_length(100))]
    pub token: String,
}

/// Who invites whoever opened the link, and to what. The page sends the token itself, because it's in
/// a part of the address that never leaves the browser.
///
/// A link that doesn't work looks the same whatever the reason.
pub async fn show(user: Option<Authenticated<User>>, session: Session) -> laravel::Result<Response> {
    let Some(opened) = opened(&session) else {
        return Ok(page(None, None).into_response());
    };

    if let Some(Authenticated(user)) = &user
        && let Some(space_id) = invites::space_of(&opened, user).await?
    {
        spaces::open(user, space_id).await?;
        forget(&session);

        return Ok(redirect!(nanos::index).into_response());
    }

    Ok(page(invites::offer(&opened).await?, sso_logins::offer().await?).into_response())
}

fn page(offer: Option<invites::Offer>, sso: Option<sso_logins::Offer>) -> Page {
    inertia::render("Invite", props! { offer, sso })
}

pub async fn store(session: Session, Valid(input): Valid<OpenInvite>) -> laravel::Result<Redirect> {
    session.put(OPENED, invites::hash(&input.token));

    Ok(redirect!(show))
}

/// The invite this browser opened.
pub fn opened(session: &Session) -> Option<String> {
    session.get(OPENED)
}

pub fn forget(session: &Session) {
    session.forget(OPENED);
}
