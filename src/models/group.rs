use laravel::auth::{Access, policy};
use laravel::db::Json;
use laravel::model::model;
use laravel::time::Timestamp;

use super::nano::{for_maker_or_owners, for_members};
use super::{Person, PullComments, Reply, User};
use crate::actions::marks::Mark;

/// A chat with several nanos of one space, for everyone in it.
#[model]
pub struct Group {
    pub id: u64,
    pub space_id: u64,
    /// Who started it, or who took it over from someone who left.
    pub creator_id: u64,
    pub name: String,
    /// Who chose that name.
    #[serde(skip)]
    pub name_by: Option<u64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// One nano's place in a group.
#[model]
pub struct Seat {
    pub id: u64,
    pub group_id: u64,
    pub nano_id: u64,
    /// What this nano has read and done in the group. No other nano sees it.
    #[serde(skip)]
    pub conversation_id: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Something everyone in a group can read.
#[model]
pub struct GroupMessage {
    pub id: u64,
    pub group_id: u64,
    /// Who wrote it, or who the nano wrote it for.
    #[serde(skip)]
    pub user_id: Option<u64>,
    /// Which nano said it, while that one still exists.
    pub nano_id: Option<u64>,
    /// The run a nano wrote it in.
    #[serde(skip)]
    pub run_id: Option<u64>,
    /// The nano's name when it said this. None for a person.
    pub author: Option<String>,
    pub text: String,
    /// The option of a nano's question they clicked to send this. The nano wrote it, so it's never in `text`.
    pub picked: Option<String>,
    /// The nanos it went to: those a person wrote to, or those a nano named and got a turn for.
    pub recipients: Json<Vec<u64>>,
    /// The messages it answers, if a person wrote it.
    #[default]
    pub replies: Json<Vec<Reply>>,
    /// The lines of a pull request it's about, if a person wrote it about some.
    #[serde(skip)]
    pub pull_comments: Option<Json<PullComments>>,
    /// Whether someone wrote it only to the other people. No nano was asked, and all of them read it with their
    /// next turn.
    #[default]
    pub for_people: bool,
    /// What a nano may repeat in it from outside.
    #[serde(skip)]
    pub mark: Option<Json<Mark>>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl GroupMessage {
    /// What a page shows of it: what they typed, or the option they clicked.
    pub fn words(&self) -> &str {
        self.picked.as_deref().unwrap_or(&self.text)
    }

    /// Whether it's for this person: they wrote it, or a nano wrote it when it worked for them.
    pub fn is_theirs(&self, person: Person) -> bool {
        self.user_id == Some(person.id())
    }
}

pub struct GroupPolicy;

#[policy]
impl GroupPolicy {
    /// Everyone in its space may.
    pub async fn manage(user: &User, group: &Group) -> laravel::Result<Access> {
        for_members(user, group.space_id).await
    }

    /// The others would lose the whole conversation.
    pub async fn delete(user: &User, group: &Group) -> laravel::Result<Access> {
        for_maker_or_owners(
            user,
            group.space_id,
            group.creator_id,
            "Only whoever started this group, or an owner of the space, can delete it.",
        )
        .await
    }
}
