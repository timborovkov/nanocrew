use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;

use crate::actions::devices::Login;
use crate::actions::groups;
use crate::actions::message_queue::{self, Words};
use crate::models::{ChatId, Group, GroupPolicy, User};
use crate::services::feed::Feed;

#[laravel::input]
#[validate(authorize(GroupPolicy::manage, route))]
pub struct NewGroupMessage {
    #[validate(required, max_length(20000))]
    pub message: String,
    /// The nanos picked from the list of mentions, because two can have the same name.
    #[validate(max_items(50))]
    #[serde(default)]
    pub mentions: Vec<u64>,
    /// It waits until the work that's going on is done.
    pub queued: Option<bool>,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    group: Group,
    session: Session,
    feed: Inject<Feed>,
    Valid(input): Valid<NewGroupMessage>,
) -> laravel::Result<Redirect> {
    let taken = if input.queued == Some(true) {
        let words = Words {
            text: &input.message,
            mentions: &input.mentions,
            ..Words::default()
        };

        message_queue::add(ChatId::Group(group.id), &user, &Login::of(&session), &words).await?
    } else {
        groups::post(&group, &user, &input.message, &input.mentions).await?
    };

    if let Err(refusal) = taken {
        invalid!("message" => refusal);
    }

    feed.space_changed(group.space_id);

    Ok(Redirect::back())
}
