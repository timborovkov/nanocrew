use laravel::model::model;
use laravel::time::Timestamp;

/// A browser someone is logged in with. Without its row, a session there doesn't count any more.
#[model]
pub struct Device {
    pub id: u64,
    pub user_id: u64,
    /// Of what its cookie holds, so the same browser stays one device after its session has expired.
    /// It logs nobody in.
    #[serde(skip)]
    pub token_hash: String,
    /// What the browser calls itself.
    pub user_agent: String,
    /// Of the token that would log it in again by itself. Logging out anywhere makes a new one.
    #[serde(skip)]
    pub remember_hash: Option<String>,
    /// Whether its cookie logged it in, not a password or passkey.
    #[serde(skip)]
    #[default]
    pub is_remembered: bool,
    /// When they last logged in there with single sign-on, for when that's required.
    pub sso_at: Option<Timestamp>,
    pub last_seen_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
