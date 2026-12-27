use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::actions::spaces;

use super::{ApprovalMode, NanoChoice, Person, Role, Space, User};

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
    /// One line that tells other nanos what to ask it for.
    #[default]
    pub introduction: String,
    /// Who wrote each of those last.
    pub name_by: Option<u64>,
    pub role_by: Option<u64>,
    pub job_by: Option<u64>,
    pub introduction_by: Option<u64>,
    /// The nano that wrote some of those, until a person says that it all looks right.
    pub written_by_nano: Option<String>,
    /// Whether it can make other nanos and change them.
    #[default]
    pub manages: bool,
    /// The request that another nano made it for.
    #[serde(skip)]
    pub made_for: Option<String>,
    /// Like `#3aa58c`. Its chat gets its colours from this too.
    pub color: String,
    /// Which pattern its face is drawn from, while it has no picture.
    #[default]
    pub glyph: u32,
    /// One of `PICTURES`, or the key of its `NanoPicture`.
    pub picture: Option<String>,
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

/// The colour of a nano nobody picked one for.
pub const COLOR: &str = "#4a5fd0";

/// The pictures there are to pick from. The page draws them, in `lib/characters.ts`.
pub const PICTURES: [&str; 12] = [
    "robot", "cat", "fox", "bear", "owl", "frog", "rabbit", "panda", "ghost", "octopus", "penguin", "alien",
];

/// A picture someone gave a nano, made anew by `actions::pictures`.
#[model]
pub struct NanoPicture {
    pub id: u64,
    pub nano_id: u64,
    pub key: String,
    pub media_type: String,
    #[serde(skip)]
    pub image: Vec<u8>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Notify {
    /// Questions, long tasks that are done, and what routines report.
    #[default]
    Everything,
    /// Only questions.
    Questions,
    Nothing,
}

impl Nano {
    /// Whether anyone but this person wrote some of what it's told about itself.
    pub fn is_described_by_others(&self, person: Person) -> bool {
        [
            (&self.name, self.name_by),
            (&self.role, self.role_by),
            (&self.job, self.job_by),
            (&self.introduction, self.introduction_by),
        ]
        .into_iter()
        .any(|(text, by)| !text.is_empty() && by != Some(person.id()))
    }

    /// The same, for what other nanos hear about it.
    pub fn is_introduced_by_others(&self, person: Person) -> bool {
        [(&self.name, self.name_by), (&self.about().to_owned(), self.about_by())]
            .into_iter()
            .any(|(text, by)| !text.trim().is_empty() && by != Some(person.id()))
    }

    /// Whether what it's told about itself is its owner's own words. Not if someone else wrote some of
    /// it, or another nano did.
    pub fn is_in_words_of(&self, person: Person) -> bool {
        self.written_by_nano.is_none() && !self.is_described_by_others(person)
    }

    /// Stands for all of its texts, so nobody writes over or agrees to something they haven't seen.
    pub fn text_version(&self) -> String {
        let text = serde_json::json!([self.name, self.role, self.job, self.introduction]).to_string();
        let digest = Sha256::digest(text.as_bytes());

        digest.iter().take(8).map(|byte| format!("{byte:02x}")).collect()
    }

    /// What it tells other nanos to ask it for.
    pub fn about(&self) -> &str {
        if self.introduction.trim().is_empty() {
            &self.role
        } else {
            &self.introduction
        }
    }

    fn about_by(&self) -> Option<u64> {
        if self.introduction.trim().is_empty() {
            self.role_by
        } else {
            self.introduction_by
        }
    }
}

/// Allow everyone in a space. For anyone else, what's in it doesn't exist.
pub async fn for_members(user: &User, space_id: u64) -> laravel::Result<Access> {
    Ok(match spaces::role(user, space_id).await? {
        Some(_) => Access::allow(),
        None => Access::deny_as_not_found(),
    })
}

/// Allow whoever made something, and the owners of its space. The others in the space hear why not.
pub async fn for_maker_or_owners(
    user: &User,
    space_id: u64,
    creator_id: u64,
    why_not: &str,
) -> laravel::Result<Access> {
    Ok(match spaces::role(user, space_id).await? {
        Some(Role::Owner) => Access::allow(),
        Some(Role::Member) if creator_id == user.id => Access::allow(),
        Some(Role::Member) => Access::deny(why_not),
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

    /// The others would lose it with everything in it.
    pub async fn delete(user: &User, nano: &Nano) -> laravel::Result<Access> {
        for_maker_or_owners(
            user,
            nano.space_id,
            nano.creator_id,
            "Only whoever hired this nano, or an owner of the space, can delete it.",
        )
        .await
    }

    /// A file of it leaves the space for good, with what others there may have written.
    pub async fn give_away(user: &User, nano: &Nano) -> laravel::Result<Access> {
        for_maker_or_owners(
            user,
            nano.space_id,
            nano.creator_id,
            "Only whoever hired this nano, or an owner of the space, can save it as a file.",
        )
        .await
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
            color: COLOR,
            conversation_id: laravel::str::uuid7().to_string(),
            sandbox: format!("nanocrew-{}", laravel::str::uuid7()),
        })
    }

    /// One that this person hired, in the first space they have.
    pub fn of(self, user: &User) -> Self {
        let space_id = crate::testing::space_of(user);
        let user_id = user.id;

        self.state(move |nano, _| {
            nano.space_id(space_id)
                .creator_id(user_id)
                .name_by(Some(user_id))
                .role_by(Some(user_id))
                .job_by(Some(user_id))
                .introduction_by(Some(user_id))
        })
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
