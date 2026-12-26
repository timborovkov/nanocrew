use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, BelongsToMany, model};
use laravel::time::Timestamp;

use super::{Nano, User};

/// A login for a website that someone keeps here, so their nanos can sign in without seeing it.
#[model]
pub struct SavedLogin {
    pub id: u64,
    pub user_id: u64,
    /// The only place it's ever typed, such as `https://example.com`.
    pub site: String,
    /// Empty where a site only wants a password.
    pub username: String,
    #[serde(skip)]
    pub encrypted_password: String,
    /// What the site's codes are made from, for a second step.
    #[serde(skip)]
    pub encrypted_code_key: Option<String>,
    /// Whether every nano may use it, rather than the ones in `nanos`.
    pub all_nanos: bool,
    /// Whether its owner says yes to each time.
    pub asks: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to_many]
    pub nanos: BelongsToMany<Nano>,
}

pub struct SavedLoginPolicy;

#[policy]
impl SavedLoginPolicy {
    pub fn manage(user: &User, login: &SavedLogin) -> Access {
        if user.id == login.user_id {
            Access::allow()
        } else {
            Access::deny_as_not_found()
        }
    }
}
