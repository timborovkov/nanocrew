use laravel::model::model;
use laravel::time::Timestamp;

/// One thing that an HTML artifact remembers, under a key it chose. `actions::artifact_data` is the only place
/// that reads and saves these, so nobody gets to see someone else's.
#[model]
pub struct ArtifactEntry {
    pub id: u64,
    pub page_id: u64,
    /// Whose it is. Everyone shares it if it's neither a user's nor a guest's.
    pub user_id: Option<u64>,
    pub guest_id: Option<u64>,
    pub key: String,
    /// JSON, just as the artifact wrote it.
    pub value: String,
    /// Goes up with every change. It goes by the clock, so a key that was deleted and comes back has another one.
    pub version: u64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
