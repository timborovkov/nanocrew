use laravel::auth::{Access, policy};
use laravel::model::{BelongsToMany, model};
use laravel::time::Timestamp;

use super::{Nano, User};

/// A computer of someone's own, where nanos they picked may run commands. A program there connects to us.
#[model]
pub struct OwnComputer {
    pub id: u64,
    pub user_id: u64,
    /// What nanos call it.
    pub name: String,
    /// The computer keeps the other half, so nobody can pretend to be it with what's saved here.
    pub public_key: String,
    /// Such as `macos` or `linux`.
    pub system: String,
    /// The user that commands run as.
    pub runs_as: String,
    /// Of the program there.
    pub version: String,
    /// What nanos should know about it. Can be empty.
    #[default]
    pub note: String,
    /// Whether its owner says yes to each command.
    pub asks: bool,
    /// Whether every nano may use it, rather than the ones in `nanos`.
    pub all_nanos: bool,
    /// Its owner stopped it there.
    #[default]
    pub paused: bool,
    /// When another program last came with its key while it was connected.
    pub replaced_at: Option<Timestamp>,
    pub last_seen_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to_many]
    pub nanos: BelongsToMany<Nano>,
}

pub struct OwnComputerPolicy;

#[policy]
impl OwnComputerPolicy {
    pub fn manage(user: &User, computer: &OwnComputer) -> Access {
        if user.id == computer.user_id {
            Access::allow()
        } else {
            Access::deny_as_not_found()
        }
    }
}

/// With this, one computer can connect for someone. It's gone once it's used.
#[model]
pub struct OwnComputerCode {
    pub id: u64,
    pub user_id: u64,
    /// The login it was made in. Without that, it doesn't count.
    pub device_id: Option<u64>,
    /// The part that says which code it is.
    pub code: String,
    #[serde(skip)]
    pub encrypted_secret: String,
    pub expires_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// This install's own key, which every computer remembers once it's connected.
#[model]
pub struct OwnComputerKey {
    pub id: u64,
    pub public_key: String,
    #[serde(skip)]
    pub encrypted_private_key: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
