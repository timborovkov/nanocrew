use laravel::auth::{Access, policy};
use laravel::db::Json;
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use super::nano::for_members;
use super::{ApprovalMode, GithubEvents, Nano, Timers, User, Words};

/// The nano that work is really for. That goes by what this one may do too, or a nano could get
/// around its own limits by asking another.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OnBehalf {
    /// Empty once it's deleted.
    pub nano_id: Option<u64>,
    pub name: String,
    /// The strictest mode on the way.
    pub mode: ApprovalMode,
    /// Whether a mail led to it, so its runs go by `mode` also when the nano is its own.
    #[serde(default)]
    pub by_mail: bool,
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
    /// What an event has to hold to start it.
    #[default]
    pub only_when: Words,
    /// Whether the nano wrote those, or took them away, after it had read words from outside.
    #[default]
    pub words_after_outside: bool,
    /// A command for its nano's computer that says whether there's anything to do. See `routine_checks`.
    pub check_command: Option<String>,
    /// Whether someone other than its owner wrote that, or the nano did after it had read words from outside.
    #[default]
    pub check_after_outside: bool,
    /// Until when it waits for something that happens once. Without one, it goes on for good.
    pub wait_until: Option<Timestamp>,
    /// Whether that has happened, or that time has passed.
    #[default]
    pub wait_over: bool,
    #[default]
    pub timers: Timers,
    pub active: bool,
    /// The first time one of those is due. Empty when nothing is planned, such as while it's paused or its nano is archived.
    pub next_run_at: Option<Timestamp>,
    /// Whether a run of a routine set that time, instead of the owner or a chat with them.
    #[default]
    pub planned_by_run: bool,
    /// How many runs in a row have failed.
    #[default]
    pub failures: u32,
    /// The part of its webhook's address that can't be guessed.
    pub webhook_id: Option<String>,
    /// Encrypted instead of hashed, because checking a signature takes the key itself. A nano can turn a
    /// webhook on, and then there's none until its owner makes one.
    #[serde(skip)]
    pub encrypted_webhook_key: Option<String>,
    /// Goes up with every new key, so a page can tell that the one it shows is old.
    #[default]
    pub webhook_version: u32,
    /// The same three for the address where GitHub says what happened.
    pub github_id: Option<String>,
    #[serde(skip)]
    pub encrypted_github_secret: Option<String>,
    #[default]
    pub github_version: u32,
    /// What has to happen there to start it.
    #[default]
    pub github_events: GithubEvents,
    /// Whether the nano let more of those in after it had read words from outside.
    #[default]
    pub events_after_outside: bool,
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
    /// Whether a stranger may have shaped its words, or what may start it. The nano reads the words, and
    /// what starts it brings more from outside.
    pub fn is_marked(&self) -> bool {
        self.written_after_outside
            || self.named_after_outside
            || self.words_after_outside
            || self.events_after_outside
            || self.check_after_outside
    }

    /// Whether something outside Nanocrew can start it.
    pub fn takes_events(&self) -> bool {
        self.webhook_id.is_some() || self.github_id.is_some()
    }

    /// Whether it still waits for something that happens once.
    pub fn waits(&self) -> bool {
        self.wait_until.is_some() && !self.wait_over
    }

    /// Whether it has something to do after its last time has passed.
    pub fn stays_on(&self) -> bool {
        self.takes_events() || self.waits()
    }

    /// Whether all its times have passed, and nothing else starts it either.
    pub fn is_over(&self, now: Timestamp) -> bool {
        !self.active && (self.wait_over || !self.stays_on() && self.timers.are_over(now))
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
            active: true,
        })
    }
}
