use laravel::model::model;
use laravel::time::Timestamp;

/// The computer someone's coding agents run on. It's apart from their nanos' computers, so they sign in once
/// and no nano can read that.
#[model]
pub struct CodingComputer {
    pub id: u64,
    pub user_id: u64,
    /// What `Sandbox` calls it.
    pub sandbox: String,
    /// Whether Claude Code was signed in when we last asked it.
    pub signed_in: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
