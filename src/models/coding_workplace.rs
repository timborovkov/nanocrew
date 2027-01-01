use laravel::auth::{Access, policy};
use laravel::model::{BelongsToMany, model};
use laravel::time::Timestamp;

use super::{CodingAgent, Nano, User};

/// Where a coding agent works when a nano gives it something to do. A nano that sends it there
/// only picks one, and any change needs its owner's yes.
#[model]
pub struct CodingWorkplace {
    pub id: u64,
    pub user_id: u64,
    /// What nanos call it.
    pub name: String,
    /// Who works there.
    #[default]
    pub agent: CodingAgent,
    /// On GitHub, such as `mara/shop`.
    pub repository: String,
    /// Where work starts from. The repository's own default without one.
    pub branch: Option<String>,
    /// What nanos should know about it. Can be empty.
    pub note: String,
    /// Whether every nano may use it, rather than the ones in `nanos`.
    pub all_nanos: bool,
    /// Whether its owner says yes to each task.
    pub asks: bool,
    /// Whether nanos follow the agent's pull requests: they have it fix what's in the way, and say when one is ready.
    #[default]
    pub follows_pulls: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to_many]
    pub nanos: BelongsToMany<Nano>,
}

pub struct CodingWorkplacePolicy;

#[policy]
impl CodingWorkplacePolicy {
    pub fn manage(user: &User, workplace: &CodingWorkplace) -> Access {
        if user.id == workplace.user_id {
            Access::allow()
        } else {
            Access::deny_as_not_found()
        }
    }
}
