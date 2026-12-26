use laravel::prelude::*;

use crate::actions::pins;
use crate::models::{ChatId, Group, GroupPolicy, Nano, NanoPolicy, User};
use crate::services::feed::Feed;

/// The nano or group it goes behind. Without one, it goes first.
#[laravel::input]
#[validate(authenticated)]
pub struct NewPlace {
    pub after_nano: Option<u64>,
    pub after_group: Option<u64>,
}

impl NewPlace {
    fn after(&self) -> Option<ChatId> {
        self.after_nano
            .map(ChatId::Nano)
            .or(self.after_group.map(ChatId::Group))
    }
}

pub async fn nano(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    feed: Inject<Feed>,
    Valid(input): Valid<NewPlace>,
) -> laravel::Result<Redirect> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    pins::place(ChatId::Nano(nano.id), input.after(), &user).await?;
    feed.person_changed(&user);

    Ok(Redirect::back())
}

pub async fn group(
    Authenticated(user): Authenticated<User>,
    group: Group,
    feed: Inject<Feed>,
    Valid(input): Valid<NewPlace>,
) -> laravel::Result<Redirect> {
    user.authorize(GroupPolicy::manage, &group).await?;

    pins::place(ChatId::Group(group.id), input.after(), &user).await?;
    feed.person_changed(&user);

    Ok(Redirect::back())
}
