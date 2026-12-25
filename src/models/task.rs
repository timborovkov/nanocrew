use laravel::ai;
use laravel::auth::{Access, policy};
use laravel::db::{self, Json};
use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::time::civil::Date;
use serde::{Deserialize, Serialize};

use super::nano::{for_maker_or_owners, for_members};
use super::{Nano, Person, User};

pub const MAX_TITLE: usize = 200;
pub const MAX_DESCRIPTION: usize = 10_000;
pub const MAX_COMMENT: usize = 5_000;

/// Something to do in a space. Its people work from one board of them.
#[model]
pub struct Task {
    pub id: u64,
    pub space_id: u64,
    /// What people call it. No other task in the space ever gets the same.
    pub number: u32,
    pub title: String,
    pub title_by: Json<Byline>,
    pub description: String,
    pub description_by: Json<Byline>,
    pub status: TaskStatus,
    pub priority: TaskPriority,
    pub due_on: Option<Date>,
    /// Who may delete it, next to the space's owners. The history says who really made it.
    pub maker_id: u64,
    /// Who does it: one of these, or nobody yet. It's only a name, and starts nothing.
    pub doer_id: Option<u64>,
    pub doer_nano_id: Option<u64>,
    /// What the nano was called that finished it, if it was deleted since.
    pub doer_name: Option<String>,
    /// When it got to the column it's in.
    pub moved_at: Timestamp,
    /// Counts up with every change, so nobody writes over what they haven't seen.
    pub version: u32,
    /// Set while it can still be brought back.
    pub deleted_at: Option<Timestamp>,
    /// Made up by the page it was added on, so sending that again adds nothing.
    pub form_key: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[model]
pub struct TaskComment {
    pub id: u64,
    pub task_id: u64,
    pub text: String,
    pub by: Json<Byline>,
    pub form_key: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// One line of a task's history. Names are kept as they were then, because whoever had one may be gone.
#[model]
pub struct TaskChange {
    pub id: u64,
    pub task_id: u64,
    pub part: TaskPart,
    pub before: Option<String>,
    pub after: Option<String>,
    /// Who those are if this is about who does it, such as `person-5` or `nano-3`.
    pub before_doer: Option<String>,
    pub after_doer: Option<String>,
    /// Nothing when nobody chose this, such as when a nano was deleted.
    pub by: Option<Json<Byline>>,
    /// What they say about it, such as how a nano checked that it's done.
    pub note: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Who wrote something, and whether it can be trusted as theirs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, db::Json)]
pub struct Byline {
    /// Who typed it, or for whom a nano wrote it.
    pub person_id: u64,
    /// The nano that wrote it, if one did.
    pub nano: Option<NanoName>,
    /// A stranger, or someone else in the space, may have had a hand in it.
    pub outside: bool,
    /// When the newest of those words were first read, for `actions::marks`. Without it, that counts
    /// as when this was written.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outside_since: Option<Timestamp>,
}

/// A nano and what it was called then. It may be gone by now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NanoName {
    pub id: u64,
    pub name: String,
}

impl<T: Into<Person>> From<T> for Byline {
    fn from(person: T) -> Self {
        Self {
            person_id: person.into().id(),
            nano: None,
            outside: false,
            outside_since: None,
        }
    }
}

impl Byline {
    /// Something a nano wrote for the person it works for.
    pub fn of_nano(nano: &Nano, person: impl Into<Person>, outside: bool) -> Self {
        Self {
            person_id: person.into().id(),
            nano: Some(NanoName {
                id: nano.id,
                name: nano.name.clone(),
            }),
            outside,
            outside_since: None,
        }
    }

    /// Whether anything but this person's own words may be in it.
    pub fn is_from_others(&self, person_id: u64) -> bool {
        self.outside || self.person_id != person_id
    }
}

/// The columns of the board, in this order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize, Enum, ai::Schema)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    #[default]
    Todo,
    Doing,
    Review,
    Done,
    WontDo,
}

impl TaskStatus {
    pub const ALL: [Self; 5] = [Self::Todo, Self::Doing, Self::Review, Self::Done, Self::WontDo];

    pub fn is_open(self) -> bool {
        !matches!(self, Self::Done | Self::WontDo)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum, ai::Schema)]
#[serde(rename_all = "snake_case")]
pub enum TaskPriority {
    Low,
    #[default]
    Normal,
    High,
    Urgent,
}

/// What a line of the history is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum TaskPart {
    Made,
    Title,
    Description,
    Status,
    Priority,
    Due,
    Doer,
    Deleted,
    Restored,
}

pub struct TaskPolicy;

#[policy]
impl TaskPolicy {
    /// Everyone in its space may read, change, move and comment on it.
    pub async fn view(user: &User, task: &Task) -> laravel::Result<Access> {
        for_members(user, task.space_id).await
    }

    pub async fn delete(user: &User, task: &Task) -> laravel::Result<Access> {
        for_maker_or_owners(
            user,
            task.space_id,
            task.maker_id,
            "Only whoever made it, or an owner of the space, can delete this task.",
        )
        .await
    }
}

pub struct TaskCommentPolicy;

#[policy]
impl TaskCommentPolicy {
    pub async fn delete(user: &User, comment: &TaskComment) -> laravel::Result<Access> {
        let Some(task) = Task::find(comment.task_id).await? else {
            return Ok(Access::deny_as_not_found());
        };

        for_maker_or_owners(
            user,
            task.space_id,
            comment.by.0.person_id,
            "Only whoever wrote it, or an owner of the space, can delete this comment.",
        )
        .await
    }
}
