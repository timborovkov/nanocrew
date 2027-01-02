use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, BelongsToMany, Faker, IntoCreate, create, factory, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use super::{Nano, User};

/// A remote MCP server or API someone connected, so their nanos can use its tools.
#[model]
pub struct McpServer {
    pub id: u64,
    pub user_id: u64,
    pub name: String,
    /// What its tools are called after. It never changes, so old chats still make sense.
    pub slug: String,
    pub kind: ServerKind,
    /// Where it is, and the only place its secret is sent.
    pub address: String,
    /// Where an API is described, if that wasn't pasted. For one that comes with Nanocrew, `apps::key_api_at`
    /// knows it.
    pub description_address: Option<String>,
    pub sign_in: SignIn,
    /// Which header carries the secret, for [`SignIn::Header`].
    pub header_name: Option<String>,
    /// A token, a header's value, or what an OAuth sign-in gave us.
    #[serde(skip)]
    pub encrypted_secret: Option<String>,
    /// What the server last said a sign-in has to allow.
    #[serde(skip)]
    pub scope: Option<String>,
    /// Whether every nano may use it, rather than the ones in `nanos`.
    pub all_nanos: bool,
    /// Whether its token also signs in `git` and `gh` on the computers of those nanos. See `github_access`.
    pub on_computers: bool,
    pub needs_sign_in: bool,
    /// Why it couldn't be used the last time, in words for its owner.
    pub problem: Option<String>,
    /// When its token ends, if the service says so or its owner typed it. Never for a sign-in, which renews itself.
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
    /// New each time its owner signs in again.
    #[serde(skip)]
    pub version: String,
    pub checked_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to]
    pub user: BelongsTo<User>,
    #[belongs_to_many]
    pub nanos: BelongsToMany<Nano>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ServerKind {
    #[default]
    Mcp,
    /// Its tools come from an OpenAPI description.
    Api,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum SignIn {
    None,
    /// Sent as `Authorization: Bearer`.
    Token,
    Header,
    Oauth,
    /// Through Composio, with the key of this install. Nobody can choose it for an address of their own
    /// (`read_way_in` refuses that), and `managed_apps::credential_at` sends the key nowhere else.
    Managed,
}

pub struct McpServerPolicy;

impl McpServer {
    /// Whether it's an API whose description was pasted, so there's nowhere to read it again.
    pub fn is_pasted(&self) -> bool {
        self.kind == ServerKind::Api && self.description_address.is_none()
    }
}

#[policy]
impl McpServerPolicy {
    pub fn manage(user: &User, server: &McpServer) -> Access {
        if user.id == server.user_id {
            Access::allow()
        } else {
            Access::deny_as_not_found()
        }
    }
}

#[factory(McpServer)]
pub struct McpServerFactory;

impl McpServerFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<McpServer> {
        create!(McpServer {
            user: User::factory(),
            name: "Notes",
            slug: "notes",
            kind: ServerKind::Mcp,
            address: "https://notes.example.com/mcp",
            sign_in: SignIn::None,
            all_nanos: true,
            on_computers: false,
            needs_sign_in: false,
            version: laravel::str::uuid7().to_string(),
        })
    }
}
