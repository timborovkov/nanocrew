use laravel::db::Json;
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use super::User;

/// The one provider people can log in with, if whoever runs the install connected one.
#[model]
pub struct SsoSetting {
    pub id: u64,
    /// What people know it as, for the button.
    pub name: String,
    /// What the provider calls itself, exactly.
    pub issuer: String,
    pub client_id: String,
    #[serde(skip)]
    pub encrypted_secret: Option<String>,
    /// Whoever has an email address there may make an account.
    pub domains: Json<Vec<String>>,
    /// Whether it's the only way to log in.
    #[default]
    pub required: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// Who someone is at a provider. Only this says whose login it is, never an email address.
#[model]
pub struct SsoAccount {
    pub id: u64,
    pub user_id: u64,
    pub issuer: String,
    /// What the provider always calls them.
    pub subject: String,
    /// Only to show, because it can change.
    pub email: Option<String>,
    pub last_used_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to]
    pub user: BelongsTo<User>,
}
