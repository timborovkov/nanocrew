use laravel::auth::{Access, policy};
use laravel::model::model;
use laravel::time::Timestamp;

use super::User;

/// A browser that shows its owner notifications.
#[model]
pub struct PushSubscription {
    pub id: u64,
    pub user_id: u64,
    /// Where to send them. A browser typed this in, so guard every request to it.
    #[serde(skip)]
    pub endpoint: String,
    #[serde(skip)]
    pub public_key: String,
    #[serde(skip)]
    pub encrypted_auth: String,
    /// What to call it, such as “Firefox on Linux”.
    pub device: String,
    /// Where they were logged in with it last, as far as anyone knows.
    #[serde(skip)]
    #[default]
    pub device_id: Option<u64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct PushSubscriptionPolicy;

#[policy]
impl PushSubscriptionPolicy {
    pub fn manage(user: &User, subscription: &PushSubscription) -> Access {
        if user.id == subscription.user_id {
            Access::allow()
        } else {
            Access::deny_as_not_found()
        }
    }
}

/// What this install signs its notifications with. Browsers only take them from the key they were
/// given when they subscribed.
#[model]
pub struct PushKey {
    pub id: u64,
    #[serde(skip)]
    pub encrypted_private_key: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// A notification on its way.
#[model]
pub struct PushMessage {
    pub id: u64,
    pub push_subscription_id: u64,
    /// Who it's about, unless that's the whole install. Without that nano there's nothing left to tell.
    pub nano_id: Option<u64>,
    #[serde(skip)]
    pub payload: String,
    #[default]
    pub attempts: u32,
    pub not_before: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
