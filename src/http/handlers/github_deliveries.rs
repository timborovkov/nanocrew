use laravel::prelude::*;
use serde_json::Value;

use super::webhooks::{count_refusal, say};
use crate::actions::github_deliveries::{self, Answer, Delivery};
use crate::actions::skipped_events::Reason;

/// Pushes with many commits are large, and most of that never reaches the model.
pub const MAX_BODY_BYTES: usize = 1024 * 1024;

/// GitHub says that something happened. It shows its user these answers.
pub async fn store(Params(github): Params<String>, request: Request) -> laravel::Result<(StatusCode, Json<Value>)> {
    let Some(body) = request.content() else {
        count_refusal(&request).await?;

        return Ok(say(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "Choose application/json as the content type.",
        ));
    };
    let delivery = Delivery {
        event: request.header("x-github-event"),
        id: request.header("x-github-delivery"),
        signature: request.header("x-hub-signature-256"),
        is_form: request
            .header("content-type")
            .is_some_and(|kind| kind.starts_with("application/x-www-form-urlencoded")),
        body,
    };

    let (status, message) = match github_deliveries::receive(&github, delivery).await? {
        Answer::Pong => (StatusCode::OK, "It works."),
        Answer::Started => (StatusCode::ACCEPTED, "Started."),
        Answer::Waiting => (
            StatusCode::ACCEPTED,
            "Received. It starts when the routine is done with the last one.",
        ),
        Answer::Repeated => (StatusCode::OK, "This was received before."),
        Answer::Refused => {
            count_refusal(&request).await?;

            (StatusCode::UNAUTHORIZED, "Wrong address or secret.")
        }
        Answer::Unreadable => (StatusCode::UNPROCESSABLE_ENTITY, "This is not an event from GitHub."),
        Answer::Paused => (StatusCode::CONFLICT, "This routine is paused."),
        Answer::Passed => (
            StatusCode::OK,
            "Nothing to do. Only finished workflows, and new reviews and comments, start a routine.",
        ),
        Answer::Skipped(Reason::Event) => (StatusCode::OK, "Skipped, because this routine doesn't use this event."),
        Answer::Skipped(Reason::Words) => (
            StatusCode::OK,
            "Skipped, because it has none of the words this routine needs.",
        ),
        Answer::Skipped(Reason::Full) => (
            StatusCode::TOO_MANY_REQUESTS,
            "Skipped, because too many others wait for this routine.",
        ),
        Answer::Skipped(Reason::Often) => (
            StatusCode::TOO_MANY_REQUESTS,
            "Skipped, because too many came within a minute.",
        ),
    };

    Ok(say(status, message))
}
