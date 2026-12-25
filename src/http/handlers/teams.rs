use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use serde_json::{Value, json};

use crate::actions::chat_apps::{inbox, setup};
use crate::models::{ChatApp, ChatKind};
use crate::services::chat_apps::Keys;
use crate::services::teams::{Keys as TeamsKeys, incoming, signature};

/// The path without the `/api` in front.
pub const ROUTE: &str = "/teams";

/// A message in Teams has at most about 100 KB, and comes twice.
pub const MAX_BODY_BYTES: usize = 1024 * 1024;

/// What Microsoft has to call.
pub fn address() -> String {
    format!("{}/api{ROUTE}", laravel::config().app.url.trim_end_matches('/'))
}

async fn current() -> laravel::Result<Option<(ChatApp, TeamsKeys)>> {
    let Some(app) = setup::current(ChatKind::Teams).await? else {
        return Ok(None);
    };

    Ok(match setup::keys(&app) {
        Some(Keys::Teams(keys)) => Some((app, keys)),
        _ => None,
    })
}

/// Teams has news. It's saved here and handled a moment later.
pub async fn store(request: Request) -> laravel::Result<(StatusCode, Json<Value>)> {
    let say = |status, words: &str| Ok((status, Json(json!({ "message": words }))));
    let call: Value = request
        .content()
        .and_then(|body| serde_json::from_slice(body).ok())
        .unwrap_or_default();
    let service = call["serviceUrl"].as_str().unwrap_or_default();
    let header = request.header("authorization").unwrap_or_default();

    let Some((app, keys)) = current().await? else {
        return refuse(&request).await;
    };

    match signature::is_right(header, &keys.app, service).await {
        Ok(true) => {}
        Ok(false) => return refuse(&request).await,
        Err(_) => return say(StatusCode::SERVICE_UNAVAILABLE, "Try again."),
    }

    if let Some(message) = incoming::read(&call, &keys.tenant) {
        inbox::receive(&app, &message).await?;
    }

    setup::note_heard(app).await?;

    say(StatusCode::OK, "Thanks.")
}

/// Turn someone away, and slow them down if they keep trying.
async fn refuse(request: &Request) -> laravel::Result<(StatusCode, Json<Value>)> {
    let caller = format!("teams-refused:{}", request.ip_network());
    rate_limit::attempt(&caller, Limit::per_minute(60)).await??;

    Ok((StatusCode::UNAUTHORIZED, Json(json!({ "message": "Wrong signature." }))))
}
