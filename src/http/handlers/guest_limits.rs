use laravel::prelude::*;
use laravel::session::Session;

use crate::actions::devices::Login;
use crate::actions::guest_chats;
use crate::models::{Page, PagePolicy};

#[laravel::input]
#[validate(authorize(PagePolicy::manage, route))]
pub struct EditGuestLimit {
    /// How often each guest may write to the nano in a day. None can with 0.
    #[validate(between(0, 500))]
    pub messages_a_day: u32,
}

pub async fn update(page: Page, session: Session, Valid(input): Valid<EditGuestLimit>) -> laravel::Result<Redirect> {
    guest_chats::limit(&page, &Login::of(&session), input.messages_a_day).await?;

    Ok(Redirect::back())
}
