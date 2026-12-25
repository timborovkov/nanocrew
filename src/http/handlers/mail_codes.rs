use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::session::Session;
use serde_json::{Value, json};

use crate::actions::devices::Login;
use crate::actions::mail::{accounts, mailbox};
use crate::http::handlers::telegram_accounts::usable;
use crate::models::User;

/// How many codes someone can get in an hour. Each can make us send one mail.
const PER_HOUR: u32 = 10;

#[laravel::input]
#[validate(authenticated)]
pub struct NewCode {
    /// Who answers once it's linked.
    pub nano_id: u64,
}

/// Make a code to mail from the address someone wants to link.
///
/// The code is in this answer and nowhere else. A redirect would have to leave it in the session.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(input): Valid<NewCode>,
) -> laravel::Result<Json<Value>> {
    let nano = usable(&user, input.nano_id).await?;

    if mailbox::current().await?.is_none() {
        return Err(laravel::abort_with(409, "Email isn’t set up yet."));
    }

    if rate_limit::attempt(&format!("mail-codes:{}", user.id), Limit::per_hour(PER_HOUR))
        .await?
        .is_err()
    {
        return Err(laravel::abort_with(429, "That’s a lot of codes. Try again in an hour."));
    }

    let offered = accounts::offer(&user, &Login::of(&session), &nano).await?;

    Ok(Json(json!({
        "code": offered.code,
        "expires_at": offered.expires_at,
    })))
}
