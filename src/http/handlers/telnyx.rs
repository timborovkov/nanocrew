use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use serde_json::{Value, json};

use crate::actions::chat_apps::{inbox, setup};
use crate::models::{ChatApp, ChatKind};
use crate::services::chat_apps::Keys;
use crate::services::telnyx::{self, Keys as TelnyxKeys};

/// A text message with everything around it takes a few kilobytes.
pub const MAX_BODY_BYTES: usize = 256 * 1024;

async fn current() -> laravel::Result<Option<(ChatApp, TelnyxKeys)>> {
    let Some(app) = setup::current(ChatKind::Sms).await? else {
        return Ok(None);
    };

    Ok(match setup::keys(&app) {
        Some(Keys::Telnyx(keys)) => Some((app, keys)),
        _ => None,
    })
}

/// Telnyx has news about text messages. What came in is saved here and handled a moment later. It only tries once
/// more if it doesn't hear that it arrived.
pub async fn store(request: Request) -> laravel::Result<(StatusCode, Json<Value>)> {
    let body = request.content().map(AsRef::as_ref).unwrap_or_default();
    let header = |name: &str| request.header(name).unwrap_or_default();
    let current = current()
        .await?
        .filter(|(_, keys)| keys.signed(body, header("telnyx-timestamp"), header("telnyx-signature-ed25519")));

    let Some((app, keys)) = current else {
        // Slow down someone who keeps guessing...
        let caller = format!("telnyx-refused:{}", request.ip_network());
        rate_limit::attempt(&caller, Limit::per_minute(60)).await??;

        return Ok((StatusCode::UNAUTHORIZED, Json(json!({ "message": "Wrong signature." }))));
    };

    let event: Value = serde_json::from_slice(body).unwrap_or_default();

    if let Some(message) = telnyx::incoming(&event, &keys.number) {
        inbox::receive(&app, &message).await?;
    }

    setup::note_heard(app).await?;

    Ok((StatusCode::OK, Json(json!({}))))
}
