use laravel::model::{BelongsTo, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use super::{McpServer, User};

/// Where one person's nanos write down what they worked on. See `actions::work_history`.
#[model]
pub struct WorkHistory {
    pub id: u64,
    pub user_id: u64,
    pub service: HistoryService,
    /// How to get there. It also says which nanos may.
    pub mcp_server_id: u64,
    /// Whether nanos write there by themselves.
    pub reports: bool,
    /// What its owner wants in there or left out. Can be empty.
    pub about: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    #[belongs_to]
    pub mcp_server: BelongsTo<McpServer>,
    #[belongs_to]
    pub user: BelongsTo<User>,
}

impl WorkHistory {
    /// Whether a nano always has this tool of the service at hand. Adding a note only counts while nanos don't
    /// report, because `report_work` is for that.
    pub fn is_at_hand(&self, tool: &str) -> bool {
        self.service.reading_tools().contains(&tool) || !self.reports && tool == self.service.note_tool()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum HistoryService {
    /// The Timeline, on thetimeline.cc or a server of their own.
    Timeline,
}

impl HistoryService {
    pub fn label(self) -> &'static str {
        match self {
            Self::Timeline => "The Timeline",
        }
    }

    /// Where it is, unless someone runs their own.
    pub fn address(self) -> &'static str {
        match self {
            Self::Timeline => "https://thetimeline.cc/api/mcp/server",
        }
    }

    /// The tool that adds a note.
    pub fn note_tool(self) -> &'static str {
        match self {
            Self::Timeline => "timeline.remember",
        }
    }

    /// The tools a nano looks things up with. It always has these at hand.
    pub fn reading_tools(self) -> &'static [&'static str] {
        match self {
            Self::Timeline => &["timeline.search", "timeline.get", "timeline.subject", "timeline.ask"],
        }
    }
}
