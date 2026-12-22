use laravel::prelude::*;
use serde_json::{Value, json};

use crate::actions::webhooks::{self, Answer, Proof};

pub const MAX_BODY_BYTES: usize = 64 * 1024;

/// Something outside Nanocrew wants to start a routine.
pub async fn store(Params(webhook): Params<String>, request: Request) -> laravel::Result<(StatusCode, Json<Value>)> {
    // A form with files has no single body to check or to hand over...
    let Some(body) = request.content() else {
        return Ok(say(StatusCode::UNSUPPORTED_MEDIA_TYPE, "Send JSON or text."));
    };

    let (status, message) = match webhooks::receive(&webhook, proof(&request), body).await? {
        Answer::Started => (StatusCode::ACCEPTED, "Started."),
        Answer::Repeated => (StatusCode::OK, "This was received before."),
        Answer::Refused => (StatusCode::UNAUTHORIZED, "Wrong address or key."),
        Answer::Paused => (StatusCode::CONFLICT, "This routine is paused."),
        Answer::Busy => (StatusCode::CONFLICT, "This routine is still busy with the last one."),
    };

    Ok(say(status, message))
}

/// A request that says it's signed has to be, even if it has a key too.
fn proof(request: &Request) -> Option<Proof<'_>> {
    let (id, timestamp, signatures) = (
        request.header("webhook-id"),
        request.header("webhook-timestamp"),
        request.header("webhook-signature"),
    );

    if id.is_some() || timestamp.is_some() || signatures.is_some() {
        return Some(Proof::Signed {
            id: id?,
            timestamp: timestamp?,
            signatures: signatures?,
        });
    }

    let (scheme, key) = request.header("authorization")?.split_once(' ')?;

    scheme.eq_ignore_ascii_case("bearer").then_some(Proof::Key(key.trim()))
}

fn say(status: StatusCode, message: &str) -> (StatusCode, Json<Value>) {
    (status, Json(json!({ "message": message })))
}
