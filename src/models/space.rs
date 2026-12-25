use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, Faker, HasMany, IntoCreate, create, factory, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use super::User;
use super::nano::for_members;
use crate::actions::spaces;

/// Where nanos live, with their chats, memory, routines and computers. Its members share all of it.
#[model]
pub struct Space {
    pub id: u64,
    pub name: String,
    /// Set as soon as someone deletes it, while its nanos are still being removed.
    pub deleted_at: Option<Timestamp>,
    /// How many tasks it ever had, so a number never means another one later.
    #[default]
    pub made_tasks: u32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[has_many]
    pub members: HasMany<SpaceMember>,
}

#[model]
pub struct SpaceMember {
    pub id: u64,
    pub space_id: u64,
    pub user_id: u64,
    pub role: Role,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to]
    pub space: BelongsTo<Space>,
    #[belongs_to]
    pub user: BelongsTo<User>,
}

/// A link that lets one person into a space. Cancelling it deletes it.
#[model]
pub struct SpaceInvite {
    pub id: u64,
    pub space_id: u64,
    pub invited_by: u64,
    /// The link holds the only copy of the token.
    pub token_hash: String,
    /// Where it was sent, if it was. Whoever has the link may use it.
    pub email: Option<String>,
    pub expires_at: Timestamp,
    pub used_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to]
    pub space: BelongsTo<Space>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// Can also rename and delete the space, and decide who's in it.
    Owner,
    Member,
}

pub struct SpacePolicy;

#[policy]
impl SpacePolicy {
    pub async fn view(user: &User, space: &Space) -> laravel::Result<Access> {
        for_members(user, space.id).await
    }

    /// Only its owners decide what it's called, who's in it and whether it stays.
    pub async fn own(user: &User, space: &Space) -> laravel::Result<Access> {
        for_owners(user, space.id).await
    }
}

/// For anyone else, there's nothing here to decide.
async fn for_owners(user: &User, space_id: u64) -> laravel::Result<Access> {
    Ok(match spaces::role(user, space_id).await? {
        Some(Role::Owner) => Access::allow(),
        _ => Access::deny_as_not_found(),
    })
}

pub struct SpaceInvitePolicy;

#[policy]
impl SpaceInvitePolicy {
    pub async fn own(user: &User, invite: &SpaceInvite) -> laravel::Result<Access> {
        for_owners(user, invite.space_id).await
    }
}

pub struct SpaceMemberPolicy;

#[policy]
impl SpaceMemberPolicy {
    /// Decide what someone else may do.
    pub async fn own(user: &User, member: &SpaceMember) -> laravel::Result<Access> {
        for_owners(user, member.space_id).await
    }

    /// Anyone may leave, and only owners take others out.
    pub async fn remove(user: &User, member: &SpaceMember) -> laravel::Result<Access> {
        if member.user_id == user.id {
            for_members(user, member.space_id).await
        } else {
            for_owners(user, member.space_id).await
        }
    }
}

#[factory(Space)]
pub struct SpaceFactory;

impl SpaceFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Space> {
        create!(Space {
            // Never the same as a person's, so tests notice when the two are mixed up. So many that none
            // comes up again as the id of a space made without a factory...
            id: fake.unique().number(1_000..=1_000_000_000_000),
            name: fake.company(),
        })
    }
}
