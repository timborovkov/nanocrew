use laravel::auth::{Access, policy};
use laravel::db::Json;
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use super::nano::for_members;
use super::{ApprovalMode, Nano, Schedule, User};

/// The nano that work is really for. That goes by what this one may do too, or a nano could get
/// around its own limits by asking another.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnBehalf {
    /// Empty once it's deleted.
    pub nano_id: Option<u64>,
    pub name: String,
    /// The strictest mode on the way.
    pub mode: ApprovalMode,
}

/// Work a nano does again and again, or once at a set time, without being asked each time.
#[model]
pub struct Routine {
    pub id: u64,
    pub user_id: u64,
    pub nano_id: u64,
    pub name: String,
    pub instruction: String,
    /// Whether the nano wrote the instruction, and whether it had read words from outside then. A person's
    /// text has the second one too, from when someone else takes the routine over until they check it.
    #[default]
    pub written_by_nano: bool,
    #[default]
    pub written_after_outside: bool,
    /// The same for the name.
    #[default]
    pub named_after_outside: bool,
    /// Set when a request from another nano led to it.
    pub on_behalf: Option<Json<OnBehalf>>,
    pub schedule: Schedule,
    pub active: bool,
    /// Empty when nothing is planned, such as while it's paused or its nano is archived.
    pub next_run_at: Option<Timestamp>,
    /// Whether a run of a routine set that time, instead of the owner or a chat with them.
    #[default]
    pub planned_by_run: bool,
    /// How many runs in a row have failed.
    #[default]
    pub failures: u32,
    /// The part of its webhook's address that can't be guessed.
    pub webhook_id: Option<String>,
    /// Encrypted instead of hashed, because checking a signature takes the key itself.
    #[serde(skip)]
    pub encrypted_webhook_key: Option<String>,
    /// Goes up with every new key, so a page can tell that the one it shows is old.
    #[default]
    pub webhook_version: u32,
    /// Whether what it comes to also goes to its owner's Telegram.
    #[default]
    pub to_telegram: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to]
    pub nano: BelongsTo<Nano>,
}

impl Routine {
    /// Whether a stranger may have shaped its words. The nano reads both of these, and nothing else
    /// about a routine is text.
    pub fn is_marked(&self) -> bool {
        self.written_after_outside || self.named_after_outside
    }
}

pub struct RoutinePolicy;

#[policy]
impl RoutinePolicy {
    /// Everyone in its nano's space may stop, pause, delete or take over a routine.
    pub async fn manage(user: &User, routine: &Routine) -> laravel::Result<Access> {
        let nano = Nano::find_or_fail(routine.nano_id).await?;

        for_members(user, nano.space_id).await
    }

    /// Only the one whose accounts and rules it uses may start it, or say what it does.
    pub async fn work(user: &User, routine: &Routine) -> laravel::Result<Access> {
        let access = Self::manage(user, routine).await?;

        Ok(if access.allowed() && user.id != routine.user_id {
            Access::deny("Take this routine over first.")
        } else {
            access
        })
    }
}

#[factory(Routine)]
pub struct RoutineFactory;

impl RoutineFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<Routine> {
        create!(Routine {
            user: User::factory(),
            nano: Nano::factory(),
            name: "Morning summary",
            instruction: "Summarise what happened.",
            schedule: Schedule::Manual,
            active: true,
        })
    }
}
