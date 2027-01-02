use laravel::prelude::*;
use laravel::session::Session;

use crate::actions::devices::Login;
use crate::actions::mail::writing;
use crate::http::handlers::telegram_accounts;
use crate::models::InstallPolicy;

#[laravel::input]
#[validate(authorize(InstallPolicy::manage))]
pub struct Limits {
    /// Whether nanos may write to people who never wrote to them.
    pub writes_first: bool,
    /// To how many in 24 hours, all nanos together.
    #[validate(between(1, 500))]
    pub most_a_day: u32,
}

pub async fn update(session: Session, Valid(input): Valid<Limits>) -> laravel::Result<Redirect> {
    writing::set(&Login::of(&session), input.writes_first, input.most_a_day).await?;

    Ok(redirect!(telegram_accounts::index))
}
