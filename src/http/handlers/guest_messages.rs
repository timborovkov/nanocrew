use axum::Extension;
use laravel::prelude::*;
use laravel::validation::invalid;

use super::guest_pages::address;
use crate::actions::guest_chats::{self, WhyNot};
use crate::actions::guests::Visit;
use crate::models::PageKind;

/// `know_guest` let them in, and `guest_chats::send` says whether they may write now.
#[laravel::input]
#[validate(anyone)]
pub struct NewGuestMessage {
    #[validate(required, max_length(4000))]
    pub text: String,
    /// Whether the artifact put it together. Only our own page asks for this, once they pressed Send under those
    /// words.
    pub from_artifact: Option<bool>,
}

/// Write to the nano that made the artifact.
pub async fn store(
    Extension(visit): Extension<Visit>,
    Valid(input): Valid<NewGuestMessage>,
) -> laravel::Result<Redirect> {
    let from_artifact = input.from_artifact.unwrap_or_default();
    laravel::abort_unless(!from_artifact || visit.page.kind == PageKind::Html, 404)?;

    if let Err(why) = guest_chats::send(&visit, &input.text, from_artifact).await? {
        laravel::abort_unless(why != WhyNot::Role, 403)?;
        invalid!("text" => why.reason());
    }

    Ok(Redirect::to(address(visit.page.id)))
}

/// Stop what the nano is doing for them.
pub async fn destroy(Extension(visit): Extension<Visit>) -> laravel::Result<Redirect> {
    laravel::abort_unless(visit.guest.role.may_write(), 403)?;
    guest_chats::stop(&visit.guest).await?;

    Ok(Redirect::to(address(visit.page.id)))
}
