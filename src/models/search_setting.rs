use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

/// Where this install's web searches go. There's at most one, and none means the search in Nanocrew's image.
#[model]
pub struct SearchSetting {
    pub id: u64,
    pub service: SearchService,
    /// Where the service is, if it's their own.
    pub address: Option<String>,
    /// Belongs to the service it was entered for.
    #[serde(skip)]
    pub encrypted_key: Option<String>,
    /// Whether the others on this install may use what costs money too.
    #[default]
    pub shared: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum SearchService {
    #[default]
    Off,
    /// The SearXNG in Nanocrew's image, where searches go until someone chose something else.
    BuiltIn,
    /// Free, and wants no key. It keeps the words.
    Keenable,
    /// One that whoever installed Nanocrew runs.
    Searxng,
    /// Costs money, unless it goes without a key.
    Firecrawl,
    /// Costs money, and passes each request on to one of many services.
    Treg,
    /// Costs money, and passes each request on to the one service that Nanocrew chose there.
    Monid,
}

impl SearchService {
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::BuiltIn => "Built-in search",
            Self::Keenable => "Keenable",
            Self::Searxng => "SearXNG",
            Self::Firecrawl => "Firecrawl",
            Self::Treg => "Treg",
            Self::Monid => "Monid",
        }
    }

    /// Whether it does nothing without a key, so it always costs money.
    pub fn needs_key(self) -> bool {
        matches!(self, Self::Treg | Self::Monid)
    }
}
