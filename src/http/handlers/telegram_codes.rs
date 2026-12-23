use laravel::prelude::*;
use serde_json::{Value, json};

use crate::actions::telegram::{accounts, bots};
use crate::http::handlers::telegram_accounts::usable;
use crate::models::User;

#[laravel::input]
#[validate(authenticated)]
pub struct NewCode {
    /// Who answers once it's linked.
    pub nano_id: u64,
}

/// Make a code that links a Telegram account.
///
/// The code is in this answer and nowhere else. A redirect would have to leave it in the session.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<NewCode>,
) -> laravel::Result<Json<Value>> {
    let nano = usable(&user, input.nano_id).await?;
    let Some(bot) = bots::current().await? else {
        return Err(laravel::abort_with(409, "Telegram isn’t set up yet."));
    };

    let offered = accounts::offer(&user, &nano).await?;

    Ok(Json(json!({
        "code": offered.code,
        "link": format!("https://t.me/{}?start={}", bot.username, offered.code),
        "expires_at": offered.expires_at,
    })))
}
