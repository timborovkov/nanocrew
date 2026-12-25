use laravel::model::model;
use laravel::time::Timestamp;

/// The key with which this install connects apps through Composio. There's at most one, and none means that
/// it's off.
#[model]
pub struct ComposioSetting {
    pub id: u64,
    #[serde(skip)]
    pub encrypted_key: String,
    /// Whether the others on this install may connect apps with it too.
    pub shared: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
