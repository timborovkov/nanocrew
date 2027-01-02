use laravel::auth::{Access, policy};
use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use super::{Page, PagePolicy, User};

/// What someone from outside a space may do with the one artifact that was shared with them. Each may do what the
/// ones before it may.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum GuestRole {
    /// Looks at it, with what it saved for everyone, and changes nothing.
    Viewer,
    /// Also uses it, so they change what it saves, and writes to its nano.
    Participant,
    /// Also has the nano change it, and goes back to older versions.
    Editor,
    /// Also invites others, decides what they may do, and deletes it. Only someone in the space makes one.
    Admin,
}

impl GuestRole {
    pub const fn may_change_data(self) -> bool {
        !matches!(self, Self::Viewer)
    }

    /// Whether they may write to the nano that made it, which whoever invited them pays for.
    pub const fn may_write(self) -> bool {
        self.may_change_data()
    }

    /// Whether they may say something about it. Everyone reads what's said.
    pub const fn may_comment(self) -> bool {
        self.may_change_data()
    }

    /// Whether they may change the artifact itself, by themselves or with its nano.
    pub const fn may_edit(self) -> bool {
        matches!(self, Self::Editor | Self::Admin)
    }

    /// Whether they may decide about the other guests, and delete the artifact.
    pub const fn may_manage(self) -> bool {
        matches!(self, Self::Admin)
    }
}

/// A link that lets people in as guests of one artifact. Ending it deletes it.
#[model]
pub struct GuestLink {
    pub id: u64,
    pub page_id: u64,
    /// Who pays for those it lets in, if they write to the nano.
    pub invited_by: u64,
    /// The guest who made it, for the one above.
    pub guest_id: Option<u64>,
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
    /// The guest who made that link, while they're there, if one did.
    pub let_in_by: Option<u64>,
    /// Who pays for what they ask of the nano, and reads it. Nobody once that person left the space.
    pub invited_by: Option<u64>,
    /// What they and the nano say to each other. Empty until they write.
    #[serde(skip)]
    pub conversation_id: Option<String>,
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

/// That a guest wrote to a nano, for how often they may. It has nothing of what they wrote, and stays when they go.
#[model]
pub struct GuestMessage {
    pub id: u64,
    pub page_id: u64,
    pub guest_id: u64,
    pub created_at: Timestamp,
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

    /// What they say to the nano is only for the two of them and whoever pays for it, if that one still uses the nano.
    pub async fn read(user: &User, guest: &PageGuest) -> laravel::Result<Access> {
        if guest.invited_by != Some(user.id) {
            return Ok(Access::deny_as_not_found());
        }

        PagePolicy::view(user, &Page::find_or_fail(guest.page_id).await?).await
    }
}
