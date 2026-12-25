use laravel::auth::{Access, policy};
use laravel::db::Json;
use laravel::model::model;
use laravel::time::Timestamp;

use super::User;

/// Lets its owner log in with their fingerprint, face or PIN. Their device keeps the secret half.
#[model]
pub struct Passkey {
    pub id: u64,
    pub user_id: u64,
    pub name: String,
    /// The host it was made for, which is the only one where browsers offer it.
    pub site: String,
    /// What the device calls it, in base64url.
    #[serde(skip)]
    pub credential_id: String,
    /// What the device calls its owner here. It says nothing about them.
    #[serde(skip)]
    pub user_handle: String,
    /// The public half as the device sent it: a COSE key, in base64url.
    #[serde(skip)]
    pub public_key: String,
    /// How browsers can reach the device, in their own words.
    #[serde(skip)]
    pub transports: Json<Vec<String>>,
    /// How often the device says it was used. Many always say 0.
    #[default]
    #[serde(skip)]
    pub uses: i64,
    /// Whether its device can copy it to others by itself. That never changes.
    #[serde(skip)]
    pub can_be_synced: bool,
    /// When that number last didn't go up. Its owner is told, because there may be two of it.
    pub copied_at: Option<Timestamp>,
    pub last_used_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct PasskeyPolicy;

#[policy]
impl PasskeyPolicy {
    pub fn manage(user: &User, passkey: &Passkey) -> Access {
        if user.id == passkey.user_id {
            Access::allow()
        } else {
            Access::deny_as_not_found()
        }
    }
}
