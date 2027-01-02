use laravel::auth::{Access, policy};
use laravel::db::Json;
use laravel::model::{BelongsTo, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use super::nano::for_maker_or_owners;
use super::{Block, Nano, NanoPolicy, User};

/// What a nano can make for people to look at. People know all of them as artifacts, and only the first
/// as a page. An artifact never changes its kind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum PageKind {
    /// Blocks, which our own components draw. Only these can show lists.
    #[default]
    Page,
    /// Markdown.
    Document,
    Code,
    /// SVG, which is only ever shown as an image, so nothing in it runs or loads.
    Drawing,
    /// A web page of its own, which is only ever shown in a frame that keeps it apart from everything.
    Html,
    /// Cells with text, numbers and formulas, as JSON. See `actions::sheets`.
    Sheet,
}

/// Something a nano made for people to look at, such as a report, a letter or a script. It belongs to its
/// nano's space.
#[model]
pub struct Page {
    pub id: u64,
    pub nano_id: u64,
    #[default]
    pub kind: PageKind,
    /// What code is written in, as its nano calls it.
    pub language: Option<String>,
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
    /// How often each guest may write to the nano in a day. None of them can if it's 0.
    #[default]
    #[serde(skip)]
    pub guest_messages_a_day: u32,
    /// The newest revision when it was first shared with a guest. They never get to older ones.
    #[serde(skip)]
    pub guests_since: Option<u32>,
    /// The latest comment from before that. They never get to those up to it either.
    #[serde(skip)]
    pub comments_since: Option<u64>,
    /// The start of its newest revision, for a card in the chat. If it isn't a page, that's a single text:
    /// how its source starts, or all of a small drawing.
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
    /// What's on a page. Empty for everything else.
    pub blocks: Json<Vec<Block>>,
    /// What everything else is made of.
    pub source: Option<String>,
    /// The keys of the pictures in those blocks, or in HTML.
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

/// What a nano may do with an artifact that another one made. All in the space may look, so that's what it is
/// without one of these.
#[model]
pub struct PageNano {
    pub id: u64,
    pub page_id: u64,
    pub nano_id: u64,
    pub role: NanoRole,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Each may do what the ones before it may.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum NanoRole {
    /// Looks at it, with what it remembers and what's said about it.
    Viewer,
    /// Also changes what it remembers, and answers comments.
    Participant,
    /// Also changes the artifact.
    Editor,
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
