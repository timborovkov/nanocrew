use axum::Extension;
use laravel::cookie::Cookie;
use laravel::inertia::{self, Page as View, props};
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;
use serde_json::json;

use super::guest_invites;
use super::pages::{content, serve};
use crate::actions::guests::{self, Joined, PATH, Visit};
use crate::actions::{artifact_comments, artifact_data, guest_chats, page_apps};

/// Holds a guest's token. Each artifact has one of its own, and browsers only send it there.
pub const COOKIE: &str = "guest";

pub fn cookie(page_id: u64, token: String) -> Cookie {
    at_page(page_id, token).forever()
}

fn at_page(page_id: u64, token: String) -> Cookie {
    Cookie::new(COOKIE, token).path(address(page_id))
}

/// The cookie to take away.
pub fn signed_out(page_id: u64) -> Cookie {
    at_page(page_id, String::new())
}

pub fn address(page_id: u64) -> String {
    format!("{PATH}/{page_id}")
}

/// Where they see it, which is also where it opens as an app. Under `address`, so the whole app is.
pub fn home(page_id: u64) -> String {
    format!("{}/app", address(page_id))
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

            Ok(Redirect::to(home(page_id))
                .with_cookie(cookie(page_id, token))
                .into_response())
        }
        Joined::Full => {
            invalid!("name" => "No more people fit in here. Ask whoever sent you the link to make room.")
        }
        Joined::Gone => Ok(gone.into_response()),
    }
}

/// Which version to show. Only editors can ask for one.
#[laravel::query]
pub struct Version {
    pub revision: Option<u32>,
}

/// The artifact, as a guest sees it. What isn't in here doesn't reach them: not its space, nor who else has it
/// unless they decide about those, nor that there are other versions unless they may go back to them. Whoever may write hears what its nano is called
/// and who pays, and nobody else does.
pub async fn show(Extension(visit): Extension<Visit>, Query(version): Query<Version>) -> laravel::Result<View> {
    let may_edit = visit.guest.role.may_edit();
    let revision = match version.revision {
        Some(number) if may_edit => visit.version(number).await?.ok_or_else(|| laravel::abort(404))?,
        // Their page may still be at an older one from when they could pick it...
        _ => visit.shown().await?,
    };
    let mut shown = content(&visit.page, &revision).await?;
    let versions = may_edit.then_some(visit.versions().await?);

    // It would say how many versions there were before...
    if !may_edit && let Some(shown) = shown.as_object_mut() {
        shown.remove("number");
    }

    let (writing, managing, reading) = (visit.clone(), visit.clone(), visit.clone());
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
            app => page_apps::card(&page),
            shown => shown,
            versions => versions,
            guest => json!({ "name": guest.name, "role": guest.role }),
            guestChat => inertia::lazy(async move || match writing.guest.role.may_write() {
                true => guest_chats::load(&writing).await.map(Some),
                false => Ok(None),
            }),
            // Only for whoever decides about the others...
            managed => inertia::lazy(async move || managing.managed().await),
            artifactComments => inertia::lazy(async move || artifact_comments::load_for_guest(&reading).await),
            artifactData => inertia::lazy(async move || artifact_data::load(&page, &guest).await),
        },
    ))
}

/// A guest leaves, so this browser is signed out and what was only theirs is gone.
pub async fn destroy(Extension(visit): Extension<Visit>) -> laravel::Result<Response> {
    guests::leave(&visit.guest).await?;

    Ok(Redirect::to(format!("{}/join?after=leaving", address(visit.page.id)))
        .without_cookie(signed_out(visit.page.id))
        .into_response())
}

pub async fn picture(
    Extension(visit): Extension<Visit>,
    Params((_, key)): Params<(u64, String)>,
) -> laravel::Result<Response> {
    Ok(serve(visit.picture(&key).await?))
}
