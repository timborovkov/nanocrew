use laravel::model::update;

use super::pages::{self, announce};
use crate::actions::devices::Login;
use crate::actions::spaces;
use crate::models::{Block, Nano, Page, PageKind, PagePicture, PageRevision};

/// Where people with a link read a page. The key comes after it.
pub const PATH: &str = "/p";

/// As hard to guess as a 256-bit key.
const KEY_CHARS: usize = 43;

/// What someone with the link gets to see. There's never anything of a list in it.
pub struct Shared {
    pub title: String,
    pub kind: PageKind,
    pub language: Option<String>,
    pub revision: PageRevision,
}

/// Let anyone with the link read a page. They see this revision until its owner shares another one, or
/// always the newest one if its owner wants that. Only a person's request may call this, never a tool.
pub async fn share(page: &Page, login: &Login, number: u32, follows: bool) -> laravel::Result<()> {
    login
        .transaction(async || {
            let mut page = Page::find(page.id).await?.ok_or_else(|| laravel::abort(404))?;

            pages::revision(&page, number)
                .await?
                .ok_or_else(|| laravel::abort_with(409, "That version is gone. Open the page again."))?;

            // A link that was turned off never works again, so every time it's a new one...
            let key = page
                .share_key
                .clone()
                .unwrap_or_else(|| laravel::str::random(KEY_CHARS));
            let title = (!follows).then(|| page.title.clone());

            update!(page {
                share_key: Some(key),
                shared_revision: (!follows).then_some(number),
                shared_title: title,
            })
            .await
        })
        .await?;

    announce(page).await
}

/// The link stops working at once.
pub async fn stop(page: &Page) -> laravel::Result<()> {
    let mut page = page.clone();

    update!(page {
        share_key: None::<String>,
        shared_revision: None::<u32>,
        shared_title: None::<String>,
    })
    .await?;

    announce(&page).await
}

/// The page behind a link, as the public may see it.
pub async fn open(key: &str) -> laravel::Result<Shared> {
    let missing = || laravel::abort(404);

    // An empty one would never match, but nothing should depend on that...
    if key.len() != KEY_CHARS {
        return Err(missing());
    }

    let page = Page::query()
        .filter(Page::share_key.eq(key))
        .first()
        .await?
        .ok_or_else(missing)?;

    // A deleted space can take a while to be cleared, but nothing in it is there any more...
    if !spaces::exists(Nano::find_or_fail(page.nano_id).await?.space_id).await? {
        return Err(missing());
    }

    let number = page.shared_revision.unwrap_or(page.revision);
    let mut revision = pages::revision(&page, number).await?.ok_or_else(missing)?;

    hide_lists(&mut revision);

    Ok(Shared {
        kind: page.kind,
        language: page.language,
        title: page.shared_title.unwrap_or(page.title),
        revision,
    })
}

/// A picture that's on the page as the public sees it. Older versions had others.
pub async fn picture(key: &str, picture: &str) -> laravel::Result<PagePicture> {
    let Shared { revision, .. } = open(key).await?;

    find_picture(&revision, picture).await
}

/// Records are only for the space, whatever the page around them says. So nobody from outside gets any.
pub(super) fn hide_lists(revision: &mut PageRevision) {
    for block in &mut revision.blocks.0 {
        if block.list().is_some() {
            *block = Block::Private;
        }
    }

    // One note is enough for several in a row...
    revision
        .blocks
        .0
        .dedup_by(|one, other| *one == Block::Private && *other == Block::Private);
}

pub(super) async fn find_picture(revision: &PageRevision, key: &str) -> laravel::Result<PagePicture> {
    let missing = || laravel::abort(404);

    if !revision.pictures.0.iter().any(|used| used == key) {
        return Err(missing());
    }

    PagePicture::query()
        .filter(PagePicture::page_id.eq(revision.page_id))
        .filter(PagePicture::key.eq(key))
        .first()
        .await?
        .ok_or_else(missing)
}
