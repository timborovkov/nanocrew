use laravel::auth::{Access, policy};
use laravel::model::model;
use laravel::time::Timestamp;

use super::User;

/// An app someone registered at a company that lets in no others, such as Google. Each connection that
/// signed in with it needs its secret, so that's only kept here.
#[model]
pub struct RegisteredApp {
    pub id: u64,
    /// The ID of its [`Registrar`](crate::services::registrars::Registrar).
    pub registrar: String,
    /// Whose it is. Everyone on this install signs in with one that's nobody's.
    pub user_id: Option<u64>,
    pub client_id: String,
    #[serde(skip)]
    pub encrypted_secret: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

pub struct RegisteredAppPolicy;

#[policy]
impl RegisteredAppPolicy {
    /// Everyone may sign in with the shared one. Only whoever runs the install may see or change it.
    pub async fn manage(user: &User, app: &RegisteredApp) -> laravel::Result<Access> {
        let is_theirs = match app.user_id {
            Some(user_id) => user_id == user.id,
            None => User::runs_install(user.id).await?,
        };

        Ok(if is_theirs {
            Access::allow()
        } else {
            Access::deny_as_not_found()
        })
    }
}
