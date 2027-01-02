use axum::Extension;
use laravel::cookie::Cookie;
use laravel::inertia::{self, Page as View, props};
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;
use serde_json::json;

use super::guest_invites;
use super::pages::{content, serve};
use crate::actions::artifact_data;
use crate::actions::guests::{self, Joined, PATH, Visit};

/// Holds a guest's token. Each artifact has one of its own, and browsers only send it there.
pub const COOKIE: &str = "guest";

pub fn cookie(page_id: u64, token: String) -> Cookie {
    at_page(page_id, token).forever()
}

fn at_page(page_id: u64, token: String) -> Cookie {
    Cookie::new(COOKIE, token).path(address(page_id))
}

pub fn address(page_id: u64) -> String {
    format!("{PATH}/{page_id}")
}

#[laravel::input]
#[validate(anyone)]
pub struct JoinAsGuest {
    /// What the others see them by.
    #[validate(required, max_length(60))]
    pub name: String,
}

/// Join by the link this browser opened.
pub async fn store(
    Params(page_id): Params<u64>,
    session: Session,
    Valid(input): Valid<JoinAsGuest>,
) -> laravel::Result<Response> {
    let gone = Redirect::to(format!("{}/join", address(page_id)));
    let Some(opened) = guest_invites::opened(&session, page_id) else {
        return Ok(gone.into_response());
    };

    match guests::join(page_id, &opened, &input.name).await? {
        Joined::In(token) => {
            guest_invites::forget(&session);

            Ok(Redirect::to(address(page_id))
                .with_cookie(cookie(page_id, token))
                .into_response())
        }
        Joined::Full => {
            invalid!("name" => "No more people fit in here. Ask whoever sent you the link to make room.")
        }
        Joined::Gone => Ok(gone.into_response()),
    }
}

/// The artifact, as a guest sees it. What isn't in here doesn't reach them: not its nano or its space, nor who
/// else has it, nor that there are other versions.
pub async fn show(Extension(visit): Extension<Visit>) -> laravel::Result<View> {
    let mut shown = content(&visit.page, &visit.shown().await?).await?;

    // It would say how many versions there were before...
    if let Some(shown) = shown.as_object_mut() {
        shown.remove("number");
    }

    let Visit { page, guest } = visit;

    Ok(inertia::render(
        "Guests/Show",
        props! {
            page => json!({
                "id": page.id,
                "kind": page.kind,
                "language": page.language,
                "title": page.title,
            }),
            shown => shown,
            guest => json!({ "name": guest.name, "role": guest.role }),
            artifactData => inertia::lazy(async move || artifact_data::load(&page, &guest).await),
        },
    ))
}

/// A guest leaves, so this browser is signed out and what was only theirs is gone.
pub async fn destroy(Extension(visit): Extension<Visit>) -> laravel::Result<Response> {
    guests::leave(&visit.guest).await?;

    Ok(Redirect::to(format!("{}/join", address(visit.page.id)))
        .without_cookie(at_page(visit.page.id, String::new()))
        .into_response())
}

pub async fn picture(
    Extension(visit): Extension<Visit>,
    Params((_, key)): Params<(u64, String)>,
) -> laravel::Result<Response> {
    Ok(serve(visit.picture(&key).await?))
}
