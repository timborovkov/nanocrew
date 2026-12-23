use laravel::inertia::{self, Page as View, props};
use laravel::prelude::*;
use laravel::validation::Sometimes;
use serde_json::json;

use super::images::inline;
use crate::actions::{self, page_links, pages, spaces};
use crate::models::{Nano, Page, PagePicture, PagePolicy, User};

#[laravel::input]
#[validate(authorize(PagePolicy::view, route))]
pub struct EditPage {
    #[validate(required, max_length(120))]
    pub title: Sometimes<String>,
    pub pinned: Sometimes<bool>,
}

#[laravel::query]
pub struct Version {
    /// Which revision to show. The newest one if it's left out.
    pub revision: Option<u32>,
    /// The key of an earlier message to show the chat around.
    pub around: Option<String>,
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    page: Page,
    Query(version): Query<Version>,
) -> laravel::Result<View> {
    user.authorize(PagePolicy::view, &page).await?;

    let shown = pages::revision(&page, version.revision.unwrap_or(page.revision))
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let nano = Nano::find_or_fail(page.nano_id).await?;
    spaces::open(&user, nano.space_id).await?;

    let chat = actions::chats::load(&nano, &user).await?;
    let carded = chat.pages();
    let (scrolled, reader) = (nano.clone(), user.clone());
    let services = actions::connections::labels(&user).await?;
    let may_manage = user.can(PagePolicy::manage, &page).await?;
    // Only for whoever could make another one...
    let link = page.share_key.as_ref().filter(|_| may_manage).map(|key| {
        json!({
            "path": format!("{}/{key}", page_links::PATH),
            "revision": page.shared_revision,
        })
    });

    Ok(inertia::render(
        "Pages/Show",
        props! {
            page => json!({
                "id": page.id,
                "title": page.title,
                "pinned": page.pinned,
                "revision": page.revision,
                "link": link,
            }),
            shown => json!({
                "number": shown.number,
                "saved_at": shown.created_at,
                "blocks": shown.blocks.0,
            }),
            versions => pages::versions(&page).await?,
            nano => &nano,
            chat => chat,
            earlier => inertia::optional(async move || {
                actions::chats::around(&scrolled, &reader, &version.around.unwrap_or_default()).await
            }),
            services => services,
            mayManage => may_manage,
            isShared => spaces::is_shared(nano.space_id).await?,
            skills => actions::skills::choices(std::slice::from_ref(&nano), &user).await?,
            pages => pages::list(nano.id, &carded).await?,
        },
    ))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    page: Page,
    Valid(input): Valid<EditPage>,
) -> laravel::Result<Redirect> {
    if let Some(title) = input.title.present() {
        // The public reads it too, and it clears the mark of a title that was a stranger's words...
        user.authorize(PagePolicy::manage, &page).await?;
        pages::rename(&page, title).await?;
    }

    if let Some(pinned) = input.pinned.present() {
        pages::pin(&page, *pinned).await?;
    }

    Ok(Redirect::back())
}

pub async fn destroy(Authenticated(user): Authenticated<User>, page: Page) -> laravel::Result<Redirect> {
    user.authorize(PagePolicy::manage, &page).await?;

    let nano_id = page.nano_id;
    pages::delete(page).await?;

    Ok(Redirect::to(format!("/nanos/{nano_id}")))
}

/// A picture on any version that's kept.
pub async fn picture(
    Authenticated(user): Authenticated<User>,
    page: Page,
    Params((_, key)): Params<(u64, String)>,
) -> laravel::Result<Response> {
    user.authorize(PagePolicy::view, &page).await?;

    let picture = PagePicture::query()
        .filter(PagePicture::page_id.eq(page.id))
        .filter(PagePicture::key.eq(key))
        .first()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    Ok(serve(picture))
}

pub fn serve(picture: PagePicture) -> Response {
    // Only `pictures::redraw` makes these, and it knows two kinds...
    let kind = if picture.media_type == "image/png" {
        "image/png"
    } else {
        "image/jpeg"
    };

    inline(picture.image, kind)
}
