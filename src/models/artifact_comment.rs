use laravel::auth::{Access, policy};
use laravel::db::{self, Json};
use laravel::model::model;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use super::nano::for_maker_or_owners;
use super::{Byline, Nano, Page, PageGuest, PagePolicy, User};

/// What someone says about an artifact or a part of it, or an answer to that.
#[model]
pub struct ArtifactComment {
    pub id: u64,
    pub page_id: u64,
    /// The comment it answers. Those never answer another one.
    pub parent_id: Option<u64>,
    /// The version they had open.
    pub revision: u32,
    /// What it's about. Nothing for the whole artifact, and for an answer.
    pub spot: Option<Json<Spot>>,
    pub text: String,
    pub by: Json<Author>,
    /// Whether a guest wrote it, or a nano while it worked for one.
    pub for_guest: bool,
    /// Made up by the page it was written on, so sending that again adds nothing.
    pub form_key: Option<String>,
    /// When its nano got to know of it.
    pub seen_at: Option<Timestamp>,
    /// When someone said that it's done.
    pub resolved_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Who said something about an artifact.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, db::Json)]
#[serde(untagged)]
pub enum Author {
    /// Someone from outside the space, who's never a `Person`. They may be gone by now.
    Guest {
        guest_id: u64,
        /// What they called themselves, so it may be anything.
        guest: String,
    },
    /// Someone in it, or a nano for them.
    Inside(Byline),
}

impl Author {
    pub const fn inside(&self) -> Option<&Byline> {
        match self {
            Self::Guest { .. } => None,
            Self::Inside(by) => Some(by),
        }
    }

    pub const fn guest_id(&self) -> Option<u64> {
        match self {
            Self::Guest { guest_id, .. } => Some(*guest_id),
            Self::Inside(_) => None,
        }
    }

    pub fn is_nano(&self) -> bool {
        self.inside().is_some_and(|by| by.nano.is_some())
    }

    /// Whether anything but this person's own words may be in it.
    pub fn is_from_others(&self, person_id: u64) -> bool {
        self.inside().is_none_or(|by| by.is_from_others(person_id))
    }
}

impl<T: Into<Byline>> From<T> for Author {
    fn from(by: T) -> Self {
        Self::Inside(by.into())
    }
}

impl From<&PageGuest> for Author {
    fn from(guest: &PageGuest) -> Self {
        Self::Guest {
            guest_id: guest.id,
            guest: guest.name.clone(),
        }
    }
}

/// A part of an artifact.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, db::Json)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Spot {
    /// Words, and some of what's around them, because the same ones can be there more than once.
    Words {
        quote: String,
        before: String,
        after: String,
    },
    /// A cell of a spreadsheet, such as B2.
    Cell { sheet: String, cell: String },
    /// A point of a drawing, in percent from its left and its top.
    Point { x: f64, y: f64 },
}

pub struct ArtifactCommentPolicy;

#[policy]
impl ArtifactCommentPolicy {
    /// Whoever sees the artifact may answer it, and say that it's done.
    pub async fn view(user: &User, comment: &ArtifactComment) -> laravel::Result<Access> {
        match Page::find(comment.page_id).await? {
            Some(page) => PagePolicy::view(user, &page).await,
            None => Ok(Access::deny_as_not_found()),
        }
    }

    pub async fn delete(user: &User, comment: &ArtifactComment) -> laravel::Result<Access> {
        let Some(page) = Page::find(comment.page_id).await? else {
            return Ok(Access::deny_as_not_found());
        };
        let Some(by) = comment.by.0.inside() else {
            // Those who decide about a guest decide about what they said too...
            return PagePolicy::manage(user, &page).await;
        };
        let nano = Nano::find_or_fail(page.nano_id).await?;

        for_maker_or_owners(
            user,
            nano.space_id,
            by.person_id,
            "Only whoever wrote it, or an owner of the space, can delete this comment.",
        )
        .await
    }
}
