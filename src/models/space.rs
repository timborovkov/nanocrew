use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, Faker, HasMany, IntoCreate, create, factory, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use super::User;
use super::nano::for_members;

/// Where nanos live, with their chats, memory, routines and computers. Its members share all of it.
#[model]
pub struct Space {
    pub id: u64,
    pub name: String,
    /// Set as soon as someone deletes it, while its nanos are still being removed.
    pub deleted_at: Option<Timestamp>,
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
}

#[factory(Space)]
pub struct SpaceFactory;

impl SpaceFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Space> {
        create!(Space {
            // Never the same as a person's, so tests notice when the two are mixed up...
            id: fake.unique().number(1_000..=1_000_000),
            name: fake.company(),
        })
    }
}
