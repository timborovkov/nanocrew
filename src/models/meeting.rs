use laravel::auth::{Access, policy};
use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use super::User;

/// Which service brings nanos into meetings on this install. There's at most one, and none means that it's off.
#[model]
pub struct MeetingSetting {
    pub id: u64,
    pub service: MeetingService,
    /// Where its API is.
    pub address: String,
    #[serde(skip)]
    pub encrypted_key: String,
    /// Whether the others on this install may use it too.
    pub shared: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum MeetingService {
    /// Vexa on a server of their own.
    OwnVexa,
    Vexa,
    Recall,
}

impl MeetingService {
    pub fn label(self) -> &'static str {
        match self {
            Self::OwnVexa | Self::Vexa => "Vexa",
            Self::Recall => "Recall.ai",
        }
    }
}

/// A meeting that a nano was sent to. What was said there comes back as a run, and stays with that.
#[model]
pub struct Meeting {
    pub id: u64,
    /// None once the nano is deleted. Someone still has to leave the call then.
    pub nano_id: Option<u64>,
    /// Who sent it there. See `Person`.
    pub user_id: Option<u64>,
    /// The run in which the nano heard what was said.
    pub run_id: Option<u64>,
    /// Which service is there for it, as the setting was then.
    pub service: MeetingService,
    pub address: String,
    /// What the service calls this visit. None if it hasn't answered yet.
    pub visit: Option<String>,
    pub platform: Platform,
    /// Which meeting it is there. It isn't enough to get in, if that takes a passcode.
    pub code: String,
    /// What its person wants from it, in the nano's words.
    pub purpose: String,
    pub status: MeetingStatus,
    /// Why it didn't work, in words for its person.
    pub problem: Option<String>,
    /// Whether the service may still have something of it, which has to go.
    #[default]
    pub kept_there: bool,
    pub joined_at: Option<Timestamp>,
    pub over_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    GoogleMeet,
    Zoom,
    Teams,
}

impl Platform {
    pub fn label(self) -> &'static str {
        match self {
            Self::GoogleMeet => "Google Meet",
            Self::Zoom => "Zoom",
            Self::Teams => "Microsoft Teams",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum MeetingStatus {
    Joining,
    /// Someone in the meeting has to let it in.
    Waiting,
    /// It hears what's said.
    Listening,
    /// It was told to leave.
    Leaving,
    /// It's over, and what was said isn't here yet.
    WritingUp,
    Done,
    /// It never got in, or what was said is lost.
    Failed,
}

impl MeetingStatus {
    pub const OPEN: [Self; 5] = [
        Self::Joining,
        Self::Waiting,
        Self::Listening,
        Self::Leaving,
        Self::WritingUp,
    ];
}

pub struct MeetingPolicy;

#[policy]
impl MeetingPolicy {
    /// Only whoever sent the nano there. The others don't know about it, and anyone who left the space may
    /// still get their nano out.
    pub async fn leave(user: &User, meeting: &Meeting) -> laravel::Result<Access> {
        Ok(if meeting.user_id == Some(user.id) {
            Access::allow()
        } else {
            Access::deny_as_not_found()
        })
    }
}
