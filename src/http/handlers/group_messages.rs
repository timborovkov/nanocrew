use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;

use crate::actions::devices::Login;
use crate::actions::groups;
use crate::actions::message_queue::{self, Words};
use crate::actions::replies::{self, Answer, Within};
use crate::models::{ChatId, Group, GroupPolicy, User};
use crate::services::feed::Feed;

#[laravel::input]
#[validate(authorize(GroupPolicy::manage, route))]
pub struct NewGroupMessage {
    #[validate(max_length(20000))]
    pub message: Option<String>,
    /// The messages in this group that it answers, each with what they wrote under it.
    #[validate(max_items(20).message("One message can answer up to :max others."))]
    #[serde(default)]
    pub replies: Vec<Answer>,
    /// The nanos picked from the list of mentions, because two can have the same name.
    #[validate(max_items(50))]
    #[serde(default)]
    pub mentions: Vec<u64>,
    /// It waits until the work that's going on is done.
    pub queued: Option<bool>,
    /// It's only for the other people, so no nano gets a turn and there's nothing to wait for.
    pub for_people: Option<bool>,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    group: Group,
    session: Session,
    feed: Inject<Feed>,
    Valid(input): Valid<NewGroupMessage>,
) -> laravel::Result<Redirect> {
    let message = input.message.unwrap_or_default();
    let written = match replies::read(Within::Group(group.id), &input.replies, &message).await? {
        Ok(written) => written,
        Err((field, problem)) => invalid!(field.as_str() => problem),
    };

    if written.text.is_empty() {
        invalid!("message" => "Write a message.");
    }

    let words = Words {
        text: &written.text,
        mentions: &input.mentions,
        replies: &written.replies,
        ..Words::default()
    };
    let taken = if input.for_people == Some(true) {
        groups::post_to_people(&group, &user, &words).await?
    } else if input.queued == Some(true) {
        message_queue::add(ChatId::Group(group.id), &user, &Login::of(&session), &words).await?
    } else {
        groups::post_words(&group, &user, &words).await?
    };

    if let Err(refusal) = taken {
        invalid!("message" => refusal);
    }

    feed.space_changed(group.space_id);

    Ok(Redirect::back())
}
