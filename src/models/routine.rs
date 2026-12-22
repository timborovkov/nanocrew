use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use super::{Nano, Schedule, User};

/// Work a nano does again and again, or once at a set time, without being asked each time.
#[model]
pub struct Routine {
    pub id: u64,
    pub user_id: u64,
    pub nano_id: u64,
    pub name: String,
    pub instruction: String,
    pub schedule: Schedule,
    pub active: bool,
    /// Empty when nothing is planned, such as while it's paused or its nano is archived.
    pub next_run_at: Option<Timestamp>,
    /// How many runs in a row have failed.
    #[default]
    pub failures: u32,
    /// The part of its webhook's address that can't be guessed.
    pub webhook_id: Option<String>,
    /// Encrypted instead of hashed, because checking a signature takes the key itself.
    #[serde(skip)]
    pub encrypted_webhook_key: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to]
    pub nano: BelongsTo<Nano>,
}

pub struct RoutinePolicy;

#[policy]
impl RoutinePolicy {
    pub fn manage(user: &User, routine: &Routine) -> Access {
        if user.id == routine.user_id {
            Access::allow()
        } else {
            Access::deny_as_not_found()
        }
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
