use laravel::auth::{Access, policy};
use laravel::db::Json;
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use super::User;

/// A provider someone connected with their own key.
#[model]
pub struct ModelConnection {
    pub id: u64,
    pub user_id: u64,
    pub provider: Provider,
    /// Where a [`Provider::Compatible`] server is.
    pub address: Option<String>,
    /// The key, or the whole account for [`Provider::ChatGpt`].
    ///
    /// Decrypted only to call the provider, so a changed `APP_KEY` doesn't break the settings page.
    #[serde(skip)]
    pub encrypted_key: Option<String>,
    /// The key's last characters or the account's email, so its owner can tell which one it is.
    pub key_hint: Option<String>,
    /// What the provider offered when the key was last tested.
    #[serde(skip)]
    pub models: Json<Vec<ListedModel>>,
    /// Whether the provider has shown that the key works. Some servers have no way to ask.
    pub checked: bool,
    /// When the provider stopped taking the key. Nothing uses it until it's replaced or works in a test.
    pub refused_at: Option<Timestamp>,
    /// When it ends, if the provider says so or its owner typed it.
    pub expires_at: Option<Timestamp>,
    #[default]
    pub expires_typed: bool,
    /// Whether its owner heard that it ends soon.
    #[default]
    pub told_soon: bool,
    /// How often in a row it was turned down without a clear reason, and since when.
    #[default]
    pub key_failures: u32,
    pub failing_since: Option<Timestamp>,
    /// New each time the key or address changes.
    #[serde(skip)]
    pub version: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to]
    pub user: BelongsTo<User>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Anthropic,
    OpenAi,
    /// OpenAI, on the plan of a ChatGPT account someone signed in to.
    ChatGpt,
    OpenRouter,
    Gemini,
    Xai,
    /// Any server that speaks OpenAI's Chat Completions API, such as Ollama.
    Compatible,
}

impl Provider {
    pub fn label(self) -> &'static str {
        match self {
            Self::Anthropic => "Anthropic",
            Self::OpenAi => "OpenAI",
            Self::ChatGpt => "ChatGPT",
            Self::OpenRouter => "OpenRouter",
            Self::Gemini => "Google Gemini",
            Self::Xai => "xAI",
            Self::Compatible => "OpenAI-compatible server",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedModel {
    pub id: String,
    pub name: String,
    /// How many tokens it can read and write in all, if its provider says so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<u64>,
}

pub struct ModelConnectionPolicy;

#[policy]
impl ModelConnectionPolicy {
    pub fn manage(user: &User, connection: &ModelConnection) -> Access {
        if user.id == connection.user_id {
            Access::allow()
        } else {
            Access::deny_as_not_found()
        }
    }
}

#[factory(ModelConnection)]
pub struct ModelConnectionFactory;

impl ModelConnectionFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<ModelConnection> {
        create!(ModelConnection {
            user: User::factory(),
            provider: Provider::Anthropic,
            address: None,
            encrypted_key: laravel::crypt::encrypt_string("sk-ant-original-key-1234").ok(),
            key_hint: Some("1234".to_owned()),
            models: Vec::<ListedModel>::new(),
            checked: true,
            version: laravel::str::uuid7().to_string(),
        })
    }
}
