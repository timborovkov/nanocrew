use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, BelongsToMany, model};
use laravel::time::Timestamp;

use super::{Nano, User};

/// A card that someone keeps here, so their nanos can pay with it without seeing it.
#[model]
pub struct PaymentCard {
    pub id: u64,
    pub user_id: u64,
    /// What its owner calls it.
    pub name: String,
    pub brand: String,
    pub last_four: String,
    /// The number, when it expires and the name on it. There's never a security code in here.
    #[serde(skip)]
    pub encrypted_details: String,
    /// Whether every nano may use it, rather than the ones in `nanos`.
    pub all_nanos: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to_many]
    pub nanos: BelongsToMany<Nano>,
}

pub struct PaymentCardPolicy;

#[policy]
impl PaymentCardPolicy {
    pub fn manage(user: &User, card: &PaymentCard) -> Access {
        if user.id == card.user_id {
            Access::allow()
        } else {
            Access::deny_as_not_found()
        }
    }
}
