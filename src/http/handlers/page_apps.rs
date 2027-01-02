use laravel::inertia::{self, Page as View, props};
use laravel::prelude::*;

use super::pages::{Opened, Version, open, read_touched};
use crate::actions::{artifact_data, artifact_problems, page_apps, page_lists, pages, spaces};
use crate::models::{Nano, Page, PagePolicy, User};

/// An artifact on its own, without the chat it came from. It's always the newest version.
pub async fn show(
    Authenticated(user): Authenticated<User>,
    page: Page,
    Query(version): Query<Version>,
) -> laravel::Result<View> {
    user.authorize(PagePolicy::view, &page).await?;

    let revision = pages::latest(&page).await?;
    let Opened {
        page: opened,
        shown,
        may_manage,
        ..
    } = open(&user, &page, &revision).await?;
    let nano = Nano::find_or_fail(page.nano_id).await?;
    spaces::open(&user, nano.space_id).await?;

    let looks = page_lists::read_looks(version.looks.as_deref());
    let touched = version.touched.as_deref().map(read_touched);
    let is_part = touched.is_some();
    let app = page_apps::card(&page);
    let (looked_at, looker) = (page.clone(), user.clone());
    let with_forms = page.clone();
    let (remembering, rememberer) = (page.clone(), user.clone());

    Ok(inertia::render(
        "Pages/App",
        props! {
            app => app,
            page => opened,
            shown => shown,
            views => inertia::lazy(async move || {
                page_lists::views(&looked_at, &revision, &looker, &looks, touched.as_deref()).await
            })
            .when(is_part, |views| views.merge().match_on("block")),
            artifactData => inertia::lazy(async move || artifact_data::load(&remembering, &rememberer).await),
            artifactProblems => inertia::lazy(async move || artifact_problems::load(&page, &user).await),
            options => inertia::optional(async move || page_lists::options(&with_forms).await),
            nano => &nano,
            mayManage => may_manage,
            isShared => spaces::is_shared(nano.space_id).await?,
        },
    ))
}
