use laravel::inertia::{self, Page as View, props};
use laravel::prelude::*;
use laravel::session::Session;

use super::pages::{can_show, serve};
use crate::actions::devices::Login;
use crate::actions::page_links::{self, Shared};
use crate::actions::{audit, libraries, pages};
use crate::models::{Did, Page, PagePolicy, User};

#[laravel::input]
#[validate(authorize(PagePolicy::manage, route))]
pub struct ShareInput {
    /// The version its owner was looking at.
    pub revision: u32,
    /// Whether the link shows every new version by itself.
    pub follows: bool,
}

/// Turn the link on, or change what it shows.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    page: Page,
    session: Session,
    Valid(input): Valid<ShareInput>,
) -> laravel::Result<Redirect> {
    page_links::share(&page, &Login::of(&session), input.revision, input.follows).await?;

    audit::by(&user, Did::LinkShared)
        .about_page(&page)
        .await?
        .save()
        .await?;

    Ok(Redirect::back())
}

pub async fn destroy(Authenticated(user): Authenticated<User>, page: Page) -> laravel::Result<Redirect> {
    user.authorize(PagePolicy::manage, &page).await?;

    page_links::stop(&page).await?;

    audit::by(&user, Did::LinkEnded).about_page(&page).await?.save().await?;

    Ok(Redirect::back())
}

/// The page, for whoever has the link. What isn't in here doesn't reach them: not who made it, nor
/// whether there are other versions.
pub async fn show(Params(key): Params<String>) -> laravel::Result<View> {
    let Shared {
        title,
        kind,
        language,
        revision,
    } = page_links::open(&key).await?;

    Ok(inertia::render(
        "Pages/Shared",
        props! {
            title => title,
            kind => kind,
            language => language,
            can_show => can_show(kind, &revision),
            inlined => pages::inlined(&revision).await?,
            misses_libraries => libraries::are_missing(kind, &revision).await?,
            blocks => revision.blocks.0,
            source => revision.source,
            savedAt => revision.created_at,
        },
    ))
}

pub async fn picture(Params((key, picture)): Params<(String, String)>) -> laravel::Result<Response> {
    Ok(serve(page_links::picture(&key, &picture).await?))
}
