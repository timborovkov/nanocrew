//! More chats with one nano, beside its main one, which is on the nano's own page.

use laravel::inertia::Page;
use laravel::prelude::*;

use super::nanos::{self, Place};
use crate::actions::side_chats;
use crate::models::{Nano, NanoPolicy, SideChat, SideChatPolicy, User};
use crate::services::sandbox::Sandbox;

#[laravel::input]
#[validate(authorize(SideChatPolicy::manage, route))]
pub struct EditSideChat {
    #[validate(required, max_length(80))]
    pub title: String,
}

/// Open an empty one. Only its opener knows of it until they write there.
pub async fn store(Authenticated(user): Authenticated<User>, nano: Nano) -> laravel::Result<Redirect> {
    user.authorize(NanoPolicy::manage, &nano).await?;
    laravel::abort_unless(side_chats::is_on(), 404)?;

    let chat = side_chats::open(&nano, &user).await?;

    Ok(redirect!(show, &chat))
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    chat: SideChat,
    sandbox: Inject<Sandbox>,
    Query(place): Query<Place>,
    request: Request,
) -> laravel::Result<Page> {
    user.authorize(SideChatPolicy::manage, &chat).await?;

    let nano = Nano::find_or_fail(chat.nano_id).await?;

    nanos::chat_page(user, nano, Some(chat), sandbox, place, &request).await
}

pub async fn update(mut chat: SideChat, Valid(input): Valid<EditSideChat>) -> laravel::Result<Redirect> {
    side_chats::rename(&mut chat, &input.title).await?;

    Ok(Redirect::back())
}

pub async fn destroy(Authenticated(user): Authenticated<User>, chat: SideChat) -> laravel::Result<Redirect> {
    user.authorize(SideChatPolicy::delete, &chat).await?;

    let nano = Nano::find_or_fail(chat.nano_id).await?;

    if let Err(refusal) = side_chats::delete(chat, &user).await? {
        return Err(laravel::abort_with(409, refusal));
    }

    Ok(redirect!(nanos::show, &nano))
}
