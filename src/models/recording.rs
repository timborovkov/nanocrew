use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use super::Nano;
use crate::services::sandbox::ScreenOf;

/// A video that a nano recorded of one of its screens.
#[model]
pub struct Recording {
    pub id: u64,
    pub nano_id: u64,
    pub screen: ScreenOf,
    pub seconds: u64,
    pub size: u64,
    /// Where it is on the private disk.
    #[serde(skip)]
    pub path: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to]
    pub nano: BelongsTo<Nano>,
}
