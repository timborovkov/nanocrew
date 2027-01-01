use laravel::auth::{Access, policy};
use laravel::db::{self, Json};
use laravel::model::model;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use super::nano::for_maker_or_owners;
use super::{Byline, Nano, Page, PagePolicy, User};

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
    pub by: Json<Byline>,
    /// Made up by the page it was written on, so sending that again adds nothing.
    pub form_key: Option<String>,
    /// When its nano got to know of it.
    pub seen_at: Option<Timestamp>,
    /// When someone said that it's done.
    pub resolved_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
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
        let nano = Nano::find_or_fail(page.nano_id).await?;

        for_maker_or_owners(
            user,
            nano.space_id,
            comment.by.0.person_id,
            "Only whoever wrote it, or an owner of the space, can delete this comment.",
        )
        .await
    }
}
