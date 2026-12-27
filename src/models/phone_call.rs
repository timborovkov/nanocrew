use laravel::auth::{Access, policy};
use laravel::db::Json;
use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use super::User;
use crate::services::calls::talk::Line;

/// The phone company that calls and text messages go through.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Carrier {
    #[default]
    Twilio,
    Telnyx,
    /// 46elks, which can't begin with a number here.
    Elks,
}

impl Carrier {
    pub const fn name(self) -> &'static str {
        match self {
            Self::Twilio => "Twilio",
            Self::Telnyx => "Telnyx",
            Self::Elks => "46elks",
        }
    }
}

/// How nanos make phone calls on this install. There's at most one, and none means that it's off.
#[model]
pub struct CallSetting {
    pub id: u64,
    #[default]
    pub carrier: Carrier,
    /// The account there.
    pub account: String,
    /// What takes our calls there. See `services::calls::Prepared`.
    pub application: Option<String>,
    /// What Telnyx signs with has this other half. It isn't secret.
    pub public_key: Option<String>,
    #[serde(skip)]
    pub encrypted_token: String,
    /// The number that calls come from.
    pub number: String,
    /// How a number has to begin, and how it mustn't, with spaces in between.
    pub allowed: String,
    pub refused: String,
    /// The voice model that speaks.
    pub model: String,
    pub most_minutes: u32,
    /// How many calls one person's nanos can make in a day.
    pub most_a_day: u32,
    /// Whether the others on this install may use it too.
    pub shared: bool,
    /// Whether people can call their nanos on this number.
    #[default]
    pub answers: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// The phone that someone calls their nano from.
#[model]
pub struct CallLink {
    pub id: u64,
    pub user_id: u64,
    /// Who answers. Empty once that nano is deleted.
    pub nano_id: Option<u64>,
    pub number: String,
    /// What they type in, because a call can look like it comes from any number.
    #[serde(skip)]
    pub encrypted_code: String,
    /// How many wrong ones came since the last right one.
    pub wrong: u32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// A call that a nano made for someone. What was said there comes back as a run, and stays with that.
#[model]
pub struct PhoneCall {
    pub id: u64,
    /// None once the nano is deleted. Someone still has to hang up then.
    pub nano_id: Option<u64>,
    /// Who it's for. See `Person`.
    pub user_id: Option<u64>,
    /// The run in which the nano heard what came of it.
    pub run_id: Option<u64>,
    /// The phone company and the account there, as the setting was then.
    #[default]
    pub carrier: Carrier,
    pub account: String,
    /// What they call it there. None if they haven't answered yet.
    pub sid: Option<String>,
    /// Whoever opens the line has to know the token. It's good for one time.
    #[serde(skip)]
    pub token_hash: String,
    pub number: String,
    /// Who that is, in the nano's words.
    pub who: String,
    pub goal: String,
    /// What may be said about its person.
    pub facts: Json<Vec<String>>,
    pub language: Option<String>,
    pub most_seconds: u32,
    pub status: CallStatus,
    /// What the one on the phone needs to know from its person.
    pub question: Option<String>,
    pub said: Json<Vec<Line>>,
    /// What came of it, in the words of the one on the phone.
    pub outcome: Option<String>,
    /// Why it ended or never began, in our words.
    pub ending: Option<String>,
    pub answered_at: Option<Timestamp>,
    pub over_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum CallStatus {
    Ringing,
    Talking,
    OnHold,
    Done,
    /// Nobody was reached.
    Failed,
}

impl CallStatus {
    pub const OPEN: [Self; 3] = [Self::Ringing, Self::Talking, Self::OnHold];
}

pub struct PhoneCallPolicy;

#[policy]
impl PhoneCallPolicy {
    /// Only whoever it's for. The others don't know about it, and anyone who left the space may still hang up.
    pub async fn steer(user: &User, call: &PhoneCall) -> laravel::Result<Access> {
        Ok(if call.user_id == Some(user.id) {
            Access::allow()
        } else {
            Access::deny_as_not_found()
        })
    }
}
