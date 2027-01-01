use std::collections::HashMap;

use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use serde_json::{Value, json};
use subtle::ConstantTimeEq;

use crate::actions::chat_apps::{inbox, outbox, setup};
use crate::models::{ChatApp, ChatKind};
use crate::services::chat_apps::Keys;
use crate::services::whatsapp::incoming::{self, News};
use crate::services::whatsapp::{self, Keys as WhatsappKeys};

/// The path without the `/api` in front.
pub const ROUTE: &str = "/whatsapp";

/// What Meta has to call.
pub fn address() -> String {
    format!("{}/api{ROUTE}", laravel::config().app.url.trim_end_matches('/'))
}

/// Meta sends up to 3 MB at once.
pub const MAX_BODY_BYTES: usize = 3 * 1024 * 1024 + 1024;

async fn current() -> laravel::Result<Option<(ChatApp, WhatsappKeys)>> {
    let Some(app) = setup::current(ChatKind::Whatsapp).await? else {
        return Ok(None);
    };

    Ok(match setup::keys(&app) {
        Some(Keys::WhatsApp(keys)) => Some((app, keys)),
        _ => None,
    })
}

/// Slow down someone who keeps guessing.
async fn count_refusal(request: &Request) -> laravel::Result<()> {
    let caller = format!("whatsapp-refused:{}", request.ip_network());
    rate_limit::attempt(&caller, Limit::per_minute(60)).await??;

    Ok(())
}

/// Meta asks whether this is the right server, when someone tells it to call here.
pub async fn show(request: Request) -> laravel::Result<(StatusCode, String)> {
    let query = request.uri().query().unwrap_or_default().to_owned();
    let asked: HashMap<_, _> = url::form_urlencoded::parse(query.as_bytes()).collect();
    let read = |name: &str| asked.get(name).map(AsRef::as_ref).unwrap_or_default();

    let is_right = current().await?.is_some_and(|(_, keys)| {
        read("hub.mode") == "subscribe"
            && bool::from(keys.greeting.as_bytes().ct_eq(read("hub.verify_token").as_bytes()))
    });

    if !is_right {
        count_refusal(&request).await?;

        return Ok((StatusCode::FORBIDDEN, "Wrong token.".to_owned()));
    }

    Ok((StatusCode::OK, read("hub.challenge").to_owned()))
}

/// Meta has news. It's saved here and handled a moment later. Until it hears that it arrived, Meta sends
/// it again.
pub async fn store(request: Request) -> laravel::Result<(StatusCode, Json<Value>)> {
    let current = current().await?.filter(|(_, keys)| {
        request.content().is_some_and(|body| {
            let signature = request.header("x-hub-signature-256").unwrap_or_default();

            keys.signed(body, signature)
        })
    });

    let Some((app, keys)) = current else {
        count_refusal(&request).await?;

        return Ok((StatusCode::UNAUTHORIZED, Json(json!({ "message": "Wrong signature." }))));
    };

    // Anything else would only come back again and again...
    let body: Value = request
        .content()
        .and_then(|body| serde_json::from_slice(body).ok())
        .unwrap_or_default();

    for news in incoming::read(&body, &keys.phone) {
        match news {
            News::Message(message) => inbox::receive(&app, &message).await?,
            News::Failed { id, code, reason } => {
                laravel::report(laravel::abort_with(
                    502,
                    format!("WhatsApp couldn’t deliver a message: error {code}, {reason}"),
                ));
                outbox::link_instead(ChatKind::Whatsapp, &id).await?;

                if let Some(problem) = whatsapp::problem(code) {
                    setup::note(ChatKind::Whatsapp, Some(problem)).await?;
                }
            }
        }
    }

    setup::note_heard(app).await?;

    Ok((StatusCode::OK, Json(json!({}))))
}
