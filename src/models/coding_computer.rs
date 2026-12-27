use laravel::db::Json;
use laravel::model::model;
use laravel::time::Timestamp;

use super::CodingAgent;

/// The computer someone's coding agents run on. It's apart from their nanos' computers, so they sign in once
/// and no nano can read that.
#[model]
pub struct CodingComputer {
    pub id: u64,
    pub user_id: u64,
    /// What `Sandbox` calls it.
    pub sandbox: String,
    /// Which agents were signed in when we last asked them.
    pub agents: Json<Vec<CodingAgent>>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
