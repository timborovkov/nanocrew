use laravel::model::model;
use laravel::time::Timestamp;

/// A deleted nano's computer that couldn't be removed yet.
#[model]
pub struct LeftoverComputer {
    pub id: u64,
    /// What `Nano::sandbox` was.
    pub sandbox: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
