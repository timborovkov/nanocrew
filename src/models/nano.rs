use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::actions::spaces;

use super::{ApprovalMode, NanoChoice, Space, User};

#[model]
pub struct Nano {
    pub id: u64,
    pub space_id: u64,
    /// Who hired it, or who took it over from someone who left.
    pub creator_id: u64,
    pub name: String,
    /// A few words shown under the name.
    #[default]
    pub role: String,
    /// What this nano is for, in someone's own words.
    pub job: String,
    /// Who wrote the job last, unless they left.
    pub job_by: Option<u64>,
    #[default]
    pub color: Color,
    /// Which pattern its face is drawn from.
    #[default]
    pub glyph: u32,
    #[serde(skip)]
    pub conversation_id: String,
    #[serde(skip)]
    pub sandbox: String,
    /// An archived nano takes no new work, and keeps everything it has.
    pub archived_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to]
    pub space: BelongsTo<Space>,
    #[belongs_to]
    pub creator: BelongsTo<User>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Color {
    #[default]
    Orange,
    Teal,
    Blue,
    Amber,
    Pink,
    Green,
}

/// Allow everyone in a space. For anyone else, what's in it doesn't exist.
pub async fn for_members(user: &User, space_id: u64) -> laravel::Result<Access> {
    Ok(match spaces::role(user, space_id).await? {
        Some(_) => Access::allow(),
        None => Access::deny_as_not_found(),
    })
}

pub struct NanoPolicy;

#[policy]
impl NanoPolicy {
    /// Everyone in its space may.
    pub async fn manage(user: &User, nano: &Nano) -> laravel::Result<Access> {
        for_members(user, nano.space_id).await
    }
}

#[factory(Nano)]
pub struct NanoFactory;

impl NanoFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Nano> {
        create!(Nano {
            space: Space::factory(),
            creator: User::factory(),
            name: fake.name(),
            job: "Keep the workspace tidy.",
            conversation_id: laravel::str::uuid7().to_string(),
            sandbox: format!("nanocrew-{}", laravel::str::uuid7()),
        })
    }

    /// One that this person hired, in the first space they have.
    pub fn of(self, user: &User) -> Self {
        let space_id = crate::testing::space_of(user);
        let user_id = user.id;

        self.state(move |nano, _| nano.space_id(space_id).creator_id(user_id).job_by(Some(user_id)))
    }

    /// One that never asks the person who hired it.
    pub fn trusted(self) -> Self {
        self.after_creating(|nano| async move {
            create!(NanoChoice {
                user_id: nano.creator_id,
                nano_id: nano.id,
                approval_mode: Some(ApprovalMode::Never),
            })
            .await?;

            Ok(())
        })
    }
}
