use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use super::User;

#[model]
pub struct Nano {
    pub id: u64,
    pub user_id: u64,
    pub name: String,
    /// What this nano is for, in its owner's words.
    pub job: String,
    /// Notes the nano keeps between conversations.
    pub memory: String,
    /// Whether it uses its computer without asking the owner first.
    pub auto_approve: bool,
    /// The model it thinks with, or its owner's main model if this is empty.
    pub model_connection_id: Option<u64>,
    pub model_name: Option<String>,
    #[serde(skip)]
    pub conversation_id: String,
    #[serde(skip)]
    pub sandbox: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to]
    pub user: BelongsTo<User>,
}

pub struct NanoPolicy;

#[policy]
impl NanoPolicy {
    pub fn manage(user: &User, nano: &Nano) -> Access {
        if user.id == nano.user_id {
            Access::allow()
        } else {
            Access::deny_as_not_found()
        }
    }
}

#[factory(Nano)]
pub struct NanoFactory;

impl NanoFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Nano> {
        create!(Nano {
            user: User::factory(),
            name: fake.name(),
            job: "Keep the workspace tidy.",
            memory: "",
            auto_approve: false,
            conversation_id: laravel::str::uuid7().to_string(),
            sandbox: format!("nanocrew-{}", laravel::str::uuid7()),
        })
    }

    pub fn trusted(self) -> Self {
        self.state(|nano, _| nano.auto_approve(true))
    }
}
