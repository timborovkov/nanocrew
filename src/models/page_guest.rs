use laravel::auth::{Access, policy};
use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use super::{Page, PagePolicy, User};

/// What someone from outside a space may do with the one artifact that was shared with them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum GuestRole {
    /// Looks at it, with what it saved for everyone, and changes nothing.
    Viewer,
    /// Also uses it, so they change what it saves.
    Participant,
}

impl GuestRole {
    pub const fn may_change_data(self) -> bool {
        matches!(self, Self::Participant)
    }
}

/// A link that lets people in as guests of one artifact. Ending it deletes it.
#[model]
pub struct GuestLink {
    pub id: u64,
    pub page_id: u64,
    pub invited_by: u64,
    pub role: GuestRole,
    /// The link holds the only copy of the token.
    pub token_hash: String,
    /// Empty if it never ends by itself.
    pub expires_at: Option<Timestamp>,
    /// Empty if there's no limit but that of the artifact.
    pub most_uses: Option<u32>,
    #[default]
    pub uses: u32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Someone who joined with such a link. They have no account, so they're never a `User` or a `Person`, and
/// `actions::guests` says what they may do. Removing them deletes this, and what was only theirs with it.
#[model]
pub struct PageGuest {
    pub id: u64,
    pub page_id: u64,
    /// The link they came by, while that's there.
    pub link_id: Option<u64>,
    /// Nobody once that person left the space.
    pub invited_by: Option<u64>,
    /// What they called themselves, so it may be anything.
    pub name: String,
    pub role: GuestRole,
    /// Their browser holds the only copy of the token.
    #[serde(skip)]
    pub token_hash: String,
    pub last_seen_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct GuestLinkPolicy;

#[policy]
impl GuestLinkPolicy {
    pub async fn manage(user: &User, link: &GuestLink) -> laravel::Result<Access> {
        PagePolicy::manage(user, &Page::find_or_fail(link.page_id).await?).await
    }
}

pub struct PageGuestPolicy;

#[policy]
impl PageGuestPolicy {
    pub async fn manage(user: &User, guest: &PageGuest) -> laravel::Result<Access> {
        PagePolicy::manage(user, &Page::find_or_fail(guest.page_id).await?).await
    }
}
