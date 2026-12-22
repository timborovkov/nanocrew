use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use super::Nano;

/// A picture of a page in a nano's browser.
#[model]
pub struct Screenshot {
    pub id: u64,
    pub nano_id: u64,
    /// The page's address, as the browser gave it.
    pub address: String,
    /// A JPEG.
    #[serde(skip)]
    pub image: Vec<u8>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to]
    pub nano: BelongsTo<Nano>,
}
