use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use super::{ApprovalMode, User};

#[model]
pub struct Nano {
    pub id: u64,
    pub user_id: u64,
    pub name: String,
    /// A few words shown under the name.
    #[default]
    pub role: String,
    /// What this nano is for, in its owner's words.
    pub job: String,
    /// One line that tells other nanos what to ask it for.
    #[default]
    pub introduction: String,
    #[default]
    pub color: Color,
    /// Which pattern its face is drawn from.
    #[default]
    pub glyph: u32,
    /// When it asks before it acts, or its owner's choice for the account if this is empty.
    pub approval_mode: Option<ApprovalMode>,
    /// The model it thinks with, or its owner's main model if this is empty.
    pub model_connection_id: Option<u64>,
    pub model_name: Option<String>,
    /// What its owner hears about it while they're not looking.
    #[default]
    pub notify: Notify,
    #[serde(skip)]
    pub conversation_id: String,
    #[serde(skip)]
    pub sandbox: String,
    /// An archived nano takes no new work, and keeps everything it has.
    pub archived_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to]
    pub user: BelongsTo<User>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Color {
    #[default]
    Orange,
    Teal,
    Blue,
    Amber,
    Pink,
    Green,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Notify {
    /// Questions, long tasks that are done, and what routines report.
    #[default]
    Everything,
    /// Only questions.
    Questions,
    Nothing,
}

pub struct NanoPolicy;

#[policy]
impl NanoPolicy {
    pub fn manage(user: &User, nano: &Nano) -> Access {
        if user.id == nano.user_id {
            Access::allow()
        } else {
            Access::deny_as_not_found()
        }
    }
}

#[factory(Nano)]
pub struct NanoFactory;

impl NanoFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Nano> {
        create!(Nano {
            user: User::factory(),
            name: fake.name(),
            job: "Keep the workspace tidy.",
            conversation_id: laravel::str::uuid7().to_string(),
            sandbox: format!("nanocrew-{}", laravel::str::uuid7()),
        })
    }

    pub fn trusted(self) -> Self {
        self.state(|nano, _| nano.approval_mode(ApprovalMode::Never))
    }
}
