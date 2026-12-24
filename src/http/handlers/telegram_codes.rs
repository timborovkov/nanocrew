use laravel::db;
use laravel::prelude::*;
use laravel::session::Session;
use serde_json::{Value, json};

use crate::actions::devices;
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
    session: Session,
    Valid(input): Valid<NewCode>,
) -> laravel::Result<Json<Value>> {
    let nano = usable(&user, input.nano_id).await?;
    let Some(bot) = bots::current().await? else {
        return Err(laravel::abort_with(409, "Telegram isn’t set up yet."));
    };

    // Under the same lock, or a logout at the same time could miss it...
    let offered = db::transaction(async |_tx| {
        devices::ensure_here(&session).await?;
        accounts::offer(&user, &nano).await
    })
    .await?;

    Ok(Json(json!({
        "code": offered.code,
        "link": format!("https://t.me/{}?start={}", bot.username, offered.code),
        "expires_at": offered.expires_at,
    })))
}
