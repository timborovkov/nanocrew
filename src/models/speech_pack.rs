use laravel::model::model;
use laravel::time::Timestamp;

/// Languages that whoever runs this install added for the server to write down. `services::voice::here` has what's
/// in each, and its file is in the storage. A restored database gets the files again.
#[model]
pub struct SpeechPack {
    pub id: u64,
    pub name: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
