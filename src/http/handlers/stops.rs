use laravel::prelude::*;

use crate::actions::runs;
use crate::models::{Nano, NanoPolicy, Room, SideChat, SideChatPolicy, User};

/// Stop what a nano is doing right now in its main chat.
pub async fn store(Authenticated(user): Authenticated<User>, nano: Nano) -> laravel::Result<Redirect> {
    user.authorize(NanoPolicy::manage, &nano).await?;

    runs::stop(&nano, Room::MAIN, &user).await?;

    Ok(Redirect::back())
}

/// Stop what it's doing in another chat.
pub async fn side_chat(Authenticated(user): Authenticated<User>, chat: SideChat) -> laravel::Result<Redirect> {
    user.authorize(SideChatPolicy::manage, &chat).await?;

    runs::stop(&Nano::find_or_fail(chat.nano_id).await?, Room::side(chat.id), &user).await?;

    Ok(Redirect::back())
}
