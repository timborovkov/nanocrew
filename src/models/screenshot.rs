use laravel::db::Json;
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use super::Nano;
use crate::services::sandbox::View;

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
    /// The run whose model saw it. Nothing for one that's only for its owner.
    #[serde(skip)]
    pub run_id: Option<u64>,
    /// What it shows, to use a point on it.
    #[serde(skip)]
    pub view: Option<Json<View>>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to]
    pub nano: BelongsTo<Nano>,
}
