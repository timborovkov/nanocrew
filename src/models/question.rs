use laravel::auth::{Access, policy};
use laravel::db::Json;
use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use super::nano::for_members;
use super::{ChatId, Nano, User};
use crate::actions::marks::Mark;

/// Something a nano asked the person it works for, with a few answers to click. Its turn is over by then, and
/// nothing waits for this: whatever they write in the chat is an answer too.
#[model]
pub struct Question {
    pub id: u64,
    pub nano_id: u64,
    /// The group it was asked in, or None for the nano's own chat.
    pub group_id: Option<u64>,
    /// Who was asked. Nobody else can click. See `Person`.
    pub user_id: u64,
    /// The run that asked.
    pub run_id: u64,
    pub text: String,
    pub options: Json<Vec<Choice>>,
    #[default]
    pub status: QuestionStatus,
    /// Which of the options they clicked.
    pub picked: Option<u32>,
    /// What the nano may repeat in it from outside.
    #[serde(skip)]
    pub mark: Option<Json<Mark>>,
    /// Whether they heard about it outside the chat, or whoever they wrote from did. That happens once.
    #[default]
    pub told: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// One answer to click.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub label: String,
    /// What it means or leads to.
    pub about: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum QuestionStatus {
    #[default]
    Open,
    Answered,
    /// They wrote something else instead.
    PassedOver,
    /// The nano asked something newer.
    Replaced,
}

/// A message outside the app that shows a question with buttons. It belongs to an account of the one app it's in.
#[model]
pub struct QuestionMessage {
    pub id: u64,
    pub question_id: u64,
    pub telegram_account_id: Option<u64>,
    pub chat_account_id: Option<u64>,
    /// What its buttons send back.
    #[serde(skip)]
    pub token: String,
    /// The message there, as that app names it, once it has arrived.
    pub sent_as: Option<String>,
    /// What it says, in Markdown, for an app that wants all of it again to take the buttons off.
    pub text: Option<String>,
    /// Whether its buttons are gone, or on their way out.
    #[default]
    pub settled: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Question {
    pub fn chat(&self) -> ChatId {
        ChatId::shared(self.nano_id, self.group_id)
    }
}

pub struct QuestionPolicy;

#[policy]
impl QuestionPolicy {
    /// Only whoever was asked, while they're in the space. For the others it isn't there.
    pub async fn answer(user: &User, question: &Question) -> laravel::Result<Access> {
        if question.user_id != user.id {
            return Ok(Access::deny_as_not_found());
        }

        for_members(user, Nano::find_or_fail(question.nano_id).await?.space_id).await
    }
}
