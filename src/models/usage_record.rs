use laravel::model::{BelongsTo, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use super::{Provider, User};

/// One answer from a model, and what it took.
#[model]
pub struct UsageRecord {
    pub id: u64,
    pub user_id: u64,
    /// The nano it was for, which may be gone by now. Dictating, reading aloud and trying
    /// out a model are for none in particular.
    pub nano_id: Option<u64>,
    pub nano_name: String,
    /// Empty for the server's own key.
    pub connection_id: Option<u64>,
    /// Empty if the server's key is for a provider Nanocrew doesn't know.
    pub provider: Option<Provider>,
    /// The model that answered, by the provider's own name for it.
    pub model: String,
    /// The one that was asked for, which providers can answer with a more exact name.
    pub asked_model: String,
    pub purpose: Purpose,
    /// Everything the model read, with what came from the provider's cache.
    pub input_tokens: u64,
    pub cached_tokens: u64,
    pub cache_write_tokens: u64,
    pub output_tokens: u64,
    /// How long the sound was. Only for [`Purpose::Listen`], [`Purpose::Call`] and [`Purpose::Talk`].
    pub seconds: Option<u32>,
    /// How much was read. Only for [`Purpose::Speak`].
    pub characters: Option<u32>,
    /// In dollars, at the provider's list price when it was priced. On a plan nobody pays this.
    pub cost: Option<f64>,
    /// When to look for a price next, or nothing once that's settled. There may be none.
    pub price_after: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to]
    pub user: BelongsTo<User>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Purpose {
    /// The nano's own work.
    Work,
    /// Checking what a nano on Auto wants to do.
    Check,
    /// Summing up the older part of a long conversation.
    Summary,
    /// Tidying what a nano remembers.
    Tidy,
    /// Writing down what someone said.
    Listen,
    /// Reading something aloud.
    Speak,
    /// Speaking to someone on the phone.
    Call,
    /// Trying out whether a model answers.
    Test,
    /// Talking with its person.
    Talk,
    /// Making or changing a picture.
    Draw,
}
