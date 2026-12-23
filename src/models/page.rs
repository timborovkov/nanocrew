use laravel::auth::{Access, policy};
use laravel::db::Json;
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use super::nano::for_maker_or_owners;
use super::{Block, Nano, NanoPolicy, User};

/// Something a nano made for people to read, such as a report or a dashboard. It belongs to its nano's
/// space.
#[model]
pub struct Page {
    pub id: u64,
    pub nano_id: u64,
    pub title: String,
    /// The nano named it after it had read something from outside, so the title may be a stranger's
    /// words.
    #[default]
    pub titled_after_outside: bool,
    #[default]
    pub pinned: bool,
    /// The number of the newest revision.
    pub revision: u32,
    /// The secret part of the page's public address. Whoever has it can read the page, so only its
    /// space gets to see it. Empty while the page is private.
    #[serde(skip)]
    pub share_key: Option<String>,
    /// The revision that people with the link see. Empty means the newest one, whatever it says.
    pub shared_revision: Option<u32>,
    /// The title they see with that revision.
    pub shared_title: Option<String>,
    /// The start of its newest revision, for a card in the chat.
    pub preview: Json<Vec<Block>>,
    /// When its newest revision was saved.
    pub saved_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to]
    pub nano: BelongsTo<Nano>,
}

/// What a page said at some point.
#[model]
pub struct PageRevision {
    pub id: u64,
    pub page_id: u64,
    /// Counts up from 1 for each page.
    pub number: u32,
    pub blocks: Json<Vec<Block>>,
    /// The keys of the pictures in those blocks.
    pub pictures: Json<Vec<String>>,
    /// Some of it was written after its nano had read something from outside.
    #[default]
    pub outside: bool,
    /// The revision its owner brought back with this one.
    pub restored_from: Option<u32>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// A picture on a page. It was redrawn, so there's nothing in it but what it shows.
#[model]
pub struct PagePicture {
    pub id: u64,
    pub page_id: u64,
    pub key: String,
    /// Tells whether the page has this picture already.
    pub digest: String,
    pub media_type: String,
    pub width: u32,
    pub height: u32,
    #[serde(skip)]
    pub image: Vec<u8>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct PagePolicy;

/// The one place that says who may do what with a page. Someone with its link is no user, so
/// `actions::page_links` answers for them.
#[policy]
impl PagePolicy {
    /// Everyone in its nano's space may read and pin it.
    pub async fn view(user: &User, page: &Page) -> laravel::Result<Access> {
        NanoPolicy::manage(user, &Nano::find_or_fail(page.nano_id).await?).await
    }

    /// Making it public, naming it, going back a version and deleting it.
    pub async fn manage(user: &User, page: &Page) -> laravel::Result<Access> {
        let nano = Nano::find_or_fail(page.nano_id).await?;

        for_maker_or_owners(
            user,
            nano.space_id,
            nano.creator_id,
            "Only whoever hired its nano, or an owner of the space, can do this.",
        )
        .await
    }
}
