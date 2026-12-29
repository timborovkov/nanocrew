use laravel::auth::{Access, Authenticatable, RememberToken, policy};
use laravel::hash::PasswordHash;
use laravel::model::{Faker, HasMany, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use laravel::time::tz::TimeZone;

use super::{ApprovalMode, Effort, Role, Space, SpaceMember};

#[model]
#[derive(Authenticatable)]
pub struct User {
    pub id: u64,
    pub name: String,
    pub email: String,
    pub email_verified_at: Option<Timestamp>,
    #[serde(skip)]
    pub password: PasswordHash,
    /// Whether they know it. Someone who came with single sign-on has one that nobody knows.
    #[default]
    pub has_password: bool,
    #[serde(skip)]
    pub remember_token: Option<RememberToken>,
    /// When they last logged out everywhere else. A login without a device is from before that.
    pub logged_out_elsewhere_at: Option<Timestamp>,
    /// Their main model, which nanos use unless they have one of their own.
    pub model_connection_id: Option<u64>,
    pub model_name: Option<String>,
    /// How much their nanos think, unless a nano says otherwise. Empty leaves it to the model.
    pub effort: Option<Effort>,
    /// How full a chat gets before its older part is summed up, in percent of what the model can read. Empty
    /// leaves it to `ai::room`.
    pub summarize_at: Option<u32>,
    /// Where their day starts. It's the browser's until they choose one.
    pub timezone: Option<String>,
    /// When their nanos ask first, unless a nano says otherwise.
    #[default]
    pub approval_mode: ApprovalMode,
    /// The model that checks actions on Auto. Without a connection it's the server's, by its name.
    /// Without either, it's the one the nano works with.
    pub approval_connection_id: Option<u64>,
    pub approval_model_name: Option<String>,
    /// The model their nanos go on with when theirs doesn't answer.
    pub backup_connection_id: Option<u64>,
    pub backup_model_name: Option<String>,
    /// The model their nanos make pictures with. They can't without one. The name stays when the connection
    /// goes, so its owner hears that it's gone.
    pub picture_connection_id: Option<u64>,
    pub picture_model_name: Option<String>,
    /// The space they opened last.
    pub space_id: Option<u64>,
    /// Whether notifications leave out who it's about and what it says. Anyone can read a locked screen.
    #[default]
    pub private_notifications: bool,
    /// Whether their nanos look back at quiet chats and learn from them. See `actions::learning`.
    #[default]
    pub nanos_learn: bool,
    /// Since when their nanos' memories are tidied at night, if they are. See `actions::tidying`.
    pub nanos_tidy_since: Option<Timestamp>,
    /// How much their nanos may spend in a month, in dollars.
    pub spending_limit: Option<f64>,
    /// When they last heard that they reached it.
    pub limit_told_at: Option<Timestamp>,
    /// Since when none of their nanos may work.
    pub nanos_paused_at: Option<Timestamp>,
    /// When they finished the welcome, or skipped it. A new account starts there.
    pub welcomed_at: Option<Timestamp>,
    /// When they put away the list of what's left to set up.
    pub setup_ended_at: Option<Timestamp>,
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

    /// Whoever runs this install, once someone has signed up.
    pub async fn installer() -> laravel::Result<Option<Self>> {
        Self::query().order_by(Self::id.asc()).first().await
    }

    /// Whether they run this install, which the first person to sign up does.
    pub async fn runs_install(user_id: u64) -> laravel::Result<bool> {
        let earlier = Self::query().filter(Self::id.lt(user_id)).exists().await?;

        Ok(!earlier)
    }
}

/// What belongs to the whole install, like where computers run. The only place that says who may
/// see or change it.
pub struct InstallPolicy;

#[policy]
impl InstallPolicy {
    pub async fn manage(user: &User) -> laravel::Result<Access> {
        Ok(if User::runs_install(user.id).await? {
            Access::allow()
        } else {
            Access::deny_as_not_found()
        })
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
            welcomed_at: laravel::now(),
            setup_ended_at: laravel::now(),
            memberships: [SpaceMember {
                space: Space::factory(),
                role: Role::Owner
            }],
        })
    }

    /// Someone who just made their account.
    pub fn newcomer(self) -> Self {
        self.state(|user, _| user.welcomed_at(None::<Timestamp>).setup_ended_at(None::<Timestamp>))
    }
}
