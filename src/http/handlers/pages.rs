use laravel::inertia::{self, Page as View, props};
use laravel::prelude::*;
use laravel::validation::Sometimes;
use serde::Serialize;
use serde_json::{Value, json};

use super::images::inline;
use crate::actions::drawings;
use crate::actions::{
    self, artifact_comments, artifact_data, artifact_problems, guests, libraries, page_links, page_lists, page_nanos,
    pages, side_chats, spaces,
};
use crate::models::{Nano, Page, PageKind, PagePicture, PagePolicy, PageRevision, User};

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
    /// What to show of the lists on it, as JSON. See `page_lists::Looks`.
    pub looks: Option<String>,
    /// The ids of the lists that changed, with commas between them, when an open page only wants what
    /// those are part of.
    pub touched: Option<String>,
}

/// An artifact that's open, as someone who may use its nano sees it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Opened {
    page: Value,
    shown: Value,
    versions: Vec<pages::Version>,
    may_manage: bool,
}

/// Get one ready to show, for someone who was let in already.
pub async fn open(user: &User, page: &Page, shown: &PageRevision) -> laravel::Result<Opened> {
    let may_manage = user.can(PagePolicy::manage, page).await?;
    // Only for whoever could make another one...
    let link = page.share_key.as_ref().filter(|_| may_manage).map(|key| {
        json!({
            "path": format!("{}/{key}", page_links::PATH),
            "revision": page.shared_revision,
        })
    });
    let from_outside = match may_manage {
        true => Some(guests::shared(page, user).await?),
        false => None,
    };

    let nanos = match may_manage {
        true => Some(page_nanos::cards(page).await?),
        false => None,
    };

    Ok(Opened {
        page: json!({
            "id": page.id,
            "kind": page.kind,
            "language": page.language,
            "title": page.title,
            "pinned": page.pinned,
            "revision": page.revision,
            "link": link,
            "has_guests": guests::has_any(page.id).await?,
            "from_outside": from_outside,
            // Whether what someone says about it now is for people outside too...
            "guests_read": guests::is_open(page.id).await?,
            "nanos": nanos,
        }),
        shown: content(page, shown).await?,
        versions: pages::versions(page).await?,
        may_manage,
    })
}

/// What there is to see of one version.
pub async fn content(page: &Page, shown: &PageRevision) -> laravel::Result<Value> {
    Ok(json!({
        "number": shown.number,
        "saved_at": shown.created_at,
        "blocks": shown.blocks.0,
        "source": shown.source,
        "inlined": pages::inlined(shown).await?,
        "misses_libraries": libraries::are_missing(page.kind, shown).await?,
        "can_show": can_show(page.kind, shown),
    }))
}

/// Whether a browser can show it. Some drawings would freeze it.
pub fn can_show(kind: PageKind, shown: &PageRevision) -> bool {
    kind != PageKind::Drawing || shown.source.as_deref().is_none_or(drawings::can_show)
}

pub fn read_touched(ids: &str) -> Vec<u64> {
    ids.split(',').filter_map(|id| id.parse().ok()).collect()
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
    let Opened {
        page: opened,
        shown: with_content,
        versions,
        may_manage,
    } = open(&user, &page, &shown).await?;
    let nano = Nano::find_or_fail(page.nano_id).await?;
    spaces::open(&user, nano.space_id).await?;

    let chat = actions::chats::load(&nano, &user).await?;
    let carded = chat.pages();
    let (scrolled, reader) = (nano.clone(), user.clone());
    let services = actions::connections::labels(&user).await?;

    let looks = page_lists::read_looks(version.looks.as_deref());
    let touched = version.touched.as_deref().map(read_touched);
    let is_part = touched.is_some();
    let (looked_at, revision, looker) = (page.clone(), shown.clone(), user.clone());
    let with_forms = page.clone();
    let (remembering, rememberer) = (page.clone(), user.clone());
    let (failing, looking) = (page.clone(), user.clone());
    let (said_of, reading) = (page.clone(), user.clone());

    Ok(inertia::render(
        "Pages/Show",
        props! {
            page => opened,
            shown => with_content,
            // Reading whole lists takes a while, so only when they're asked for...
            views => inertia::lazy(async move || {
                page_lists::views(&looked_at, &revision, &looker, &looks, touched.as_deref()).await
            })
            .when(is_part, |views| views.merge().match_on("block")),
            artifactData => inertia::lazy(async move || artifact_data::load(&remembering, &rememberer).await),
            artifactProblems => inertia::lazy(async move || artifact_problems::load(&failing, &looking).await),
            artifactComments => inertia::lazy(async move || artifact_comments::load(&said_of, &reading).await),
            options => inertia::optional(async move || page_lists::options(&with_forms).await),
            versions => versions,
            nano => &nano,
            chat => chat,
            earlier => inertia::optional(async move || {
                actions::chats::around(&scrolled, &reader, &version.around.unwrap_or_default()).await
            }),
            services => services,
            mayManage => may_manage,
            isShared => spaces::is_shared(nano.space_id).await?,
            skills => actions::skills::choices(std::slice::from_ref(&nano), &user).await?,
            pages => pages::list(&nano, &carded).await?,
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

/// Where it's deleted from.
#[laravel::query]
pub struct DeletedFrom {
    /// The chat beside which it's listed, if that isn't its nano's main one.
    pub side_chat: Option<u64>,
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    page: Page,
    Query(from): Query<DeletedFrom>,
) -> laravel::Result<Redirect> {
    user.authorize(PagePolicy::manage, &page).await?;

    let nano_id = page.nano_id;
    pages::delete(page).await?;

    Ok(Redirect::to(side_chats::address(nano_id, from.side_chat).await?))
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
