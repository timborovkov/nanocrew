use laravel::auth::{Authenticatable, RememberToken};
use laravel::hash::PasswordHash;
use laravel::model::{Faker, HasMany, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use laravel::time::tz::TimeZone;

use super::{ApprovalMode, Role, Space, SpaceMember};

#[model]
#[derive(Authenticatable)]
pub struct User {
    pub id: u64,
    pub name: String,
    pub email: String,
    pub email_verified_at: Option<Timestamp>,
    #[serde(skip)]
    pub password: PasswordHash,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    /// Their main model, which nanos use unless they have one of their own.
    pub model_connection_id: Option<u64>,
    pub model_name: Option<String>,
    /// Where their day starts. It's the browser's until they choose one.
    pub timezone: Option<String>,
    /// When their nanos ask first, unless a nano says otherwise.
    #[default]
    pub approval_mode: ApprovalMode,
    /// The model that checks actions on Auto. Without a connection it's the server's, by its name.
    /// Without either there's none, and the owner is asked.
    pub approval_connection_id: Option<u64>,
    pub approval_model_name: Option<String>,
    /// The space they opened last.
    pub space_id: Option<u64>,
    /// Whether notifications leave out who it's about and what it says. Anyone can read a locked screen.
    #[default]
    pub private_notifications: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[has_many]
    pub memberships: HasMany<SpaceMember>,
}

impl User {
    pub fn zone(&self) -> TimeZone {
        self.timezone
            .as_deref()
            .and_then(|name| TimeZone::get(name).ok())
            .unwrap_or(TimeZone::UTC)
    }
}

#[factory(User)]
pub struct UserFactory;

impl UserFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<User> {
        create!(User {
            name: fake.name(),
            email: fake.unique().email(),
            email_verified_at: laravel::now(),
            password: "password",
            memberships: [SpaceMember {
                space: Space::factory(),
                role: Role::Owner
            }],
        })
    }

    pub fn unverified(self) -> Self {
        self.state(|user, _| user.email_verified_at(None::<Timestamp>))
    }
}
