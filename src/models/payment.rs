use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

/// A payment that someone said yes to. It's written down before anything is typed, so whatever happens then,
/// it's known that there was one.
#[model]
pub struct Payment {
    pub id: u64,
    pub user_id: u64,
    pub nano_id: Option<u64>,
    pub payment_card_id: Option<u64>,
    /// The chain of the run it was for.
    pub chain: String,
    /// Where it was typed, such as `https://shop.example`.
    pub site: String,
    /// Where the browser was right after.
    pub landed_at: Option<String>,
    /// The card, as its owner knows it.
    pub card: String,
    /// What the nano said it costs, and what it's for.
    pub amount: String,
    pub purchase: String,
    pub status: PaymentStatus,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// How far it got. None of them says that the money is gone, because only the site knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum PaymentStatus {
    /// It was under way when that was last heard. So if it's over, nobody knows how it went.
    Began,
    NotTyped,
    /// The card was typed, and the button wasn't pressed.
    Typed,
    Pressed,
}
