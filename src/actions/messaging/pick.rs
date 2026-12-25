//! The nanos that someone can pick from outside the app.

use laravel::auth::Authorizable;

use crate::actions::spaces;
use crate::models::{Nano, NanoPolicy, Person, User};

/// How many to choose from. Telegram has room for this many buttons.
const MAX_CHOICES: u64 = 50;

/// One of the nanos someone may pick.
pub async fn usable(person: impl Into<Person>, nano_id: u64) -> laravel::Result<Option<Nano>> {
    let Some(nano) = Nano::find(nano_id).await? else {
        return Ok(None);
    };
    let user = User::find_or_fail(person.into().id()).await?;
    let is_allowed = user.can(NanoPolicy::manage, &nano).await?;

    Ok(Some(nano).filter(|nano| is_allowed && nano.archived_at.is_none()))
}

/// Every nano in every space they're in.
pub async fn choices(person: impl Into<Person>) -> laravel::Result<Vec<Nano>> {
    let spaces = spaces::of(person).await?;

    Nano::query()
        .filter(Nano::space_id.is_in(spaces.iter().map(|space| space.id)))
        .filter(Nano::archived_at.is_null())
        .order_by(Nano::id.asc())
        .limit(MAX_CHOICES)
        .get()
        .await
}
