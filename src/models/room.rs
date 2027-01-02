use laravel::db;
use serde::{Deserialize, Serialize};

use super::ChatId;

/// Which of a nano's chats something belongs to: its main chat, another one that someone opened with it, or a group.
///
/// Its two columns are private, so nothing outside this file can take "no group" for "the nano's main chat". Ask for
/// `chat`, and the compiler wants an answer for each kind there is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, db::Embed)]
pub struct Room {
    group_id: Option<u64>,
    side_chat_id: Option<u64>,
}

impl Room {
    /// The chat every nano has. What comes from elsewhere goes there, such as mail or a routine.
    pub const MAIN: Self = Self {
        group_id: None,
        side_chat_id: None,
    };

    pub const fn group(id: u64) -> Self {
        Self {
            group_id: Some(id),
            ..Self::MAIN
        }
    }

    pub const fn side(id: u64) -> Self {
        Self {
            side_chat_id: Some(id),
            ..Self::MAIN
        }
    }

    /// None for what has no room of its own: a subagent is in that of its nano, and a guest is outside all of them.
    pub const fn of(chat: ChatId) -> Option<Self> {
        match chat {
            ChatId::Nano(_) => Some(Self::MAIN),
            ChatId::Side(id) => Some(Self::side(id)),
            ChatId::Group(id) => Some(Self::group(id)),
            ChatId::Subagent(_) | ChatId::Guest(_) => None,
        }
    }

    pub const fn chat(self, nano_id: u64) -> ChatId {
        match (self.group_id, self.side_chat_id) {
            (Some(id), _) => ChatId::Group(id),
            (None, Some(id)) => ChatId::Side(id),
            (None, None) => ChatId::Nano(nano_id),
        }
    }

    /// The group, for what only matters in one. None says nothing about which of the nano's own chats it is.
    pub const fn in_group(self) -> Option<u64> {
        self.group_id
    }

    /// The chat that someone opened beside the main one, for what can't happen in a group.
    pub const fn in_side(self) -> Option<u64> {
        self.side_chat_id
    }

    /// Whether the nano is alone there with the people of its space: in its main chat or another of its own.
    pub const fn is_nanos(self) -> bool {
        self.group_id.is_none()
    }
}

impl<M> RoomColumns<M> {
    /// All of a nano's own chats, and no group.
    pub fn is_nanos(self) -> db::Condition {
        self.group_id.is_null()
    }

    pub fn in_groups(self, ids: Vec<u64>) -> db::Condition {
        self.group_id.is_in(ids)
    }
}
