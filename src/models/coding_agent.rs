use laravel::ai;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};

/// A program that writes code by itself, on its owner's coding computer. `actions::coding_agents` knows how each
/// one works.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum, ai::Schema)]
#[serde(rename_all = "snake_case")]
pub enum CodingAgent {
    #[default]
    Claude,
    Codex,
    Grok,
    Vibe,
}

impl CodingAgent {
    pub const ALL: [Self; 4] = [Self::Claude, Self::Codex, Self::Grok, Self::Vibe];

    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
            Self::Grok => "Grok Build",
            Self::Vibe => "Mistral Vibe",
        }
    }

    /// What the coding computer calls it, which is also what its branches begin with.
    pub fn slug(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Grok => "grok",
            Self::Vibe => "vibe",
        }
    }
}
