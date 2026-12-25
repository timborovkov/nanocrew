use laravel::prelude::*;

use crate::actions;
use crate::models::{Meeting, MeetingPolicy, User};

/// Have a nano leave a meeting.
pub async fn destroy(Authenticated(user): Authenticated<User>, meeting: Meeting) -> laravel::Result<Redirect> {
    user.authorize(MeetingPolicy::leave, &meeting).await?;

    actions::meetings::leave(&meeting).await?;

    Ok(Redirect::back())
}
