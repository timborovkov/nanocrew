use laravel::model::model;
use laravel::time::Timestamp;

/// What artifacts may do on this install. There's at most one, and none means nobody changed anything.
#[model]
pub struct ArtifactSetting {
    pub id: u64,
    /// Whether HTML may load libraries and fonts from the places in `actions::sources`.
    pub loads_libraries: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
