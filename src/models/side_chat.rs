use laravel::auth::{Access, policy};
use laravel::model::model;
use laravel::time::Timestamp;

use super::nano::{for_maker_or_owners, for_members};
use super::{Nano, User};

/// Another chat with a nano, beside its main one. That one has no row here: it's the nano's `conversation_id`, and
/// nobody can delete it.
///
/// The nano is the same everywhere, with one memory, one computer and one set of rules. A chat has its own messages,
/// queue, subagents, cards and questions, and a stop there ends only what's in it.
#[model]
pub struct SideChat {
    pub id: u64,
    pub nano_id: u64,
    /// Who opened it. None once they're gone.
    pub user_id: Option<u64>,
    /// Empty until someone writes there.
    #[default]
    pub title: String,
    #[serde(skip)]
    pub conversation_id: String,
    /// When someone last wrote there. Until then, only whoever opened it knows it's there.
    pub used_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct SideChatPolicy;

#[policy]
impl SideChatPolicy {
    /// Whoever may open its nano.
    pub async fn manage(user: &User, chat: &SideChat) -> laravel::Result<Access> {
        for_members(user, Nano::find_or_fail(chat.nano_id).await?.space_id).await
    }

    /// The others would lose the whole conversation.
    pub async fn delete(user: &User, chat: &SideChat) -> laravel::Result<Access> {
        for_maker_or_owners(
            user,
            Nano::find_or_fail(chat.nano_id).await?.space_id,
            // Nobody has this one...
            chat.user_id.unwrap_or_default(),
            "Only whoever opened this chat, or an owner of the space, can delete it.",
        )
        .await
    }
}
