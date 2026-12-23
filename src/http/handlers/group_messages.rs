use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::groups;
use crate::models::{Group, GroupPolicy, User};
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
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    group: Group,
    feed: Inject<Feed>,
    Valid(input): Valid<NewGroupMessage>,
) -> laravel::Result<Redirect> {
    if let Err(refusal) = groups::post(&group, &user, &input.message, &input.mentions).await? {
        invalid!("message" => refusal);
    }

    feed.space_changed(group.space_id);

    Ok(Redirect::back())
}
