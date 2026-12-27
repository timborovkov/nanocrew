use laravel::db::{FromRow, Json};
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::McpServer;
use crate::services::api::Operation;

/// One tool of an [`McpServer`], as the server last described it.
#[model]
pub struct McpTool {
    pub id: u64,
    pub mcp_server_id: u64,
    pub name: String,
    pub description: String,
    pub input_schema: Value,
    /// How to use it, for a tool of an API.
    #[serde(skip)]
    pub operation: Option<Json<Operation>>,
    /// Only the server's own word for it, so nothing may depend on it.
    pub read_only: bool,
    /// Why nanos can't use it, if they can't.
    pub problem: Option<String>,
    /// Stands for its description and inputs.
    pub fingerprint: String,
    /// The one its owner has seen. Until it matches, the tool asks first.
    pub approved_fingerprint: Option<String>,
    pub rule: ToolRule,
    /// Whether the server still has it. Rules outlive a tool that comes and goes.
    pub offered: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to]
    pub mcp_server: BelongsTo<McpServer>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ToolRule {
    /// The nano's own way of asking.
    #[default]
    Default,
    Allow,
    Ask,
    Block,
}

/// Whether its owner knows what a tool does today.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Review {
    Seen,
    New,
    Changed,
}

impl Review {
    fn of(fingerprint: &str, approved: Option<&str>) -> Self {
        match approved {
            Some(approved) if approved == fingerprint => Self::Seen,
            Some(_) => Self::Changed,
            None => Self::New,
        }
    }
}

impl McpTool {
    pub fn review(&self) -> Review {
        Review::of(&self.fingerprint, self.approved_fingerprint.as_deref())
    }

    pub fn is_usable(&self) -> bool {
        self.offered && self.problem.is_none() && self.rule != ToolRule::Block
    }
}

/// A tool that its server has, without what models are told about it. That can be a lot, and what a nano may do
/// is looked up before each of its steps.
#[derive(FromRow)]
pub struct ToolFacts {
    pub id: u64,
    pub mcp_server_id: u64,
    pub name: String,
    pub operation: Option<Json<Operation>>,
    pub problem: Option<String>,
    pub fingerprint: String,
    pub approved_fingerprint: Option<String>,
    pub rule: ToolRule,
}

impl ToolFacts {
    pub fn review(&self) -> Review {
        Review::of(&self.fingerprint, self.approved_fingerprint.as_deref())
    }

    pub fn is_usable(&self) -> bool {
        self.problem.is_none() && self.rule != ToolRule::Block
    }
}

#[factory(McpTool)]
pub struct McpToolFactory;

impl McpToolFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<McpTool> {
        create!(McpTool {
            mcp_server: McpServer::factory(),
            name: "search",
            description: "Search the notes.",
            input_schema: json!({ "type": "object", "properties": { "query": { "type": "string" } } }),
            read_only: true,
            fingerprint: "seen",
            approved_fingerprint: Some("seen".to_owned()),
            rule: ToolRule::Default,
            offered: true,
        })
    }
}
