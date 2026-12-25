use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

/// Where nanos' computers can be.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    /// Docker on this machine.
    Local,
    Railway,
    E2b,
    Daytona,
}

impl Place {
    pub const ALL: [Self; 4] = [Self::Local, Self::Railway, Self::E2b, Self::Daytona];

    pub fn label(self) -> &'static str {
        match self {
            Self::Local => "This machine",
            Self::Railway => "Railway",
            Self::E2b => "E2B",
            Self::Daytona => "Daytona",
        }
    }

    pub fn needs_key(self) -> bool {
        self != Self::Local
    }
}

/// What there was to bring over from an old computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Brought {
    Files,
    /// Its workspace was empty.
    Nothing,
    /// The computer isn't there any more.
    Gone,
}

/// A computer that was made, and where. It's written down before the computer is made and crossed
/// out once it's gone, so none is forgotten: not after a switch, a crash or a failed removal.
#[model]
pub struct Computer {
    pub id: u64,
    /// What `Nano::sandbox` is, or was if the nano is gone.
    pub sandbox: String,
    pub place: Place,
    /// What came of bringing its files to where nanos have their computers now.
    pub brought: Option<Brought>,
    /// The folder they're in there, unless they're where they were.
    pub brought_to: Option<String>,
    /// Why they couldn't be brought over.
    pub bring_problem: Option<String>,
    /// Whether a copy began that may have left things on the nano's computer. False again once they were
    /// cleared away, or that was tried.
    #[default]
    pub may_have_left: bool,
    /// Who connected it to their Tailscale network, for as long as it is.
    pub tailnet_by: Option<u64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Computer {
    /// How the names of those start that "Test connection" makes and removes again.
    pub const TRIAL: &str = "nanocrew-test-";
}

/// What the install's owner set up for a place.
#[model]
pub struct ComputerPlace {
    pub id: u64,
    pub place: Place,
    /// Whether nanos' computers are here. Without any, the server's configuration decides.
    #[default]
    pub chosen: bool,
    /// Decrypted only to reach the place, so a changed `APP_KEY` doesn't break the settings page.
    #[serde(skip)]
    pub encrypted_key: Option<String>,
    pub key_hint: Option<String>,
    /// Whose key it is, as the provider says. Computers can't be reached with another account's.
    #[serde(skip)]
    pub account: Option<String>,
    /// What the provider calls the work it's doing before computers can be there, while it goes on.
    pub setup: Option<String>,
    /// Why that failed.
    pub setup_problem: Option<String>,
    /// Who connected it, to show them how it goes.
    pub set_up_by: Option<u64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
