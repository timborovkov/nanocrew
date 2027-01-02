use laravel::auth::{Access, policy};
use laravel::db::Json;
use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use super::nano::for_members;
use super::{ChatId, Group, Nano, Reply, SideChat, User};
use crate::actions::uploads::Kept;

/// A message that someone wrote while a chat was busy, and that waits for its turn. It's no run yet, so
/// nothing that looks at a nano's work sees it.
#[model]
pub struct QueuedMessage {
    pub id: u64,
    /// The nano whose main chat it's for, or one of the others below.
    pub nano_id: Option<u64>,
    pub side_chat_id: Option<u64>,
    pub group_id: Option<u64>,
    pub user_id: u64,
    pub text: String,
    /// They become uploads when it goes.
    pub files: Json<Vec<Kept>>,
    /// The nanos picked from the list of mentions.
    pub mentions: Json<Vec<u64>>,
    /// The messages it answers.
    #[default]
    pub replies: Json<Vec<Reply>>,
    /// The nano's question in the group that was open when they wrote this. A later one isn't what it answers.
    pub question_id: Option<u64>,
    /// The same, for a question with options.
    pub open_question_id: Option<u64>,
    /// Its place among what this person queued in this chat.
    pub position: u32,
    /// Why it doesn't go by itself. All that someone queued in a chat is paused at once.
    pub paused: Option<Pause>,
    /// Why this one couldn't go when its turn came.
    pub problem: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl QueuedMessage {
    pub fn chat(&self) -> Option<ChatId> {
        self.group_id
            .map(ChatId::Group)
            .or(self.side_chat_id.map(ChatId::Side))
            .or(self.nano_id.map(ChatId::Nano))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Pause {
    Stopped,
    /// The work before it went wrong, or wasn't finished.
    Failed,
}

pub struct QueuedMessagePolicy;

#[policy]
impl QueuedMessagePolicy {
    /// Only whoever wrote it. The others don't know it's there.
    pub async fn manage(user: &User, message: &QueuedMessage) -> laravel::Result<Access> {
        if message.user_id != user.id {
            return Ok(Access::deny_as_not_found());
        }

        let space_id = match message.chat() {
            Some(ChatId::Nano(id)) => Nano::find_or_fail(id).await?.space_id,
            Some(ChatId::Side(id)) => {
                let nano_id = SideChat::find_or_fail(id).await?.nano_id;

                Nano::find_or_fail(nano_id).await?.space_id
            }
            Some(ChatId::Group(id)) => Group::find_or_fail(id).await?.space_id,
            Some(ChatId::Subagent(_) | ChatId::Guest(_)) | None => return Ok(Access::deny_as_not_found()),
        };

        for_members(user, space_id).await
    }
}
