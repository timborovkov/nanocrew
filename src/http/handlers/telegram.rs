use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use serde_json::{Value, json};
use subtle::ConstantTimeEq;

use crate::actions::telegram::{bots, inbox};

pub const MAX_BODY_BYTES: usize = 256 * 1024;

/// Telegram has news. It's saved here and handled a moment later, because Telegram sends it again
/// when an answer takes long.
pub async fn store(request: Request) -> laravel::Result<(StatusCode, Json<Value>)> {
    let bot = bots::current().await?;
    let secret = bot
        .as_ref()
        .and_then(|bot| laravel::crypt::decrypt_string(bot.encrypted_secret.as_ref()?).ok());
    let sent = request.header("x-telegram-bot-api-secret-token").unwrap_or_default();
    let is_telegram = secret.is_some_and(|secret| bool::from(secret.as_bytes().ct_eq(sent.as_bytes())));

    if !is_telegram {
        // Slow down someone who keeps guessing...
        let caller = format!("telegram-refused:{}", request.ip_network());
        rate_limit::attempt(&caller, Limit::per_minute(60)).await??;

        return Ok((StatusCode::UNAUTHORIZED, Json(json!({ "message": "Wrong secret." }))));
    }

    // Anything else would only come back again and again...
    if let Some(bot) = bot
        && let Some(update) = request.content().and_then(|body| serde_json::from_slice(body).ok())
        && !inbox::receive(&bot, &[update]).await?
    {
        return Err(laravel::abort_with(409, "The bot just changed."));
    }

    Ok((StatusCode::OK, Json(json!({}))))
}
