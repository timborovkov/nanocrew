use laravel::http::{Response, StatusCode, UploadedFile};
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;
use serde_json::{Value, json};

use crate::actions::devices::Login;
use crate::actions::voice::{self, Unheard};
use crate::models::User;
use crate::services::voice::listen::Sound;
use crate::services::voice::{Failure, Turns};

#[laravel::input]
#[validate(authenticated)]
pub struct NewDictation {
    pub sound: UploadedFile,
    /// How long it is, for a provider that doesn't say so.
    pub seconds: Option<u32>,
    /// Where their voice goes, if they read that just now.
    #[validate(max_length(2300))]
    pub told: Option<String>,
}

/// Write down what someone said. The sound is gone after this, and the text is theirs to send.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    session: Session,
    turns: Inject<Turns>,
    Valid(input): Valid<NewDictation>,
) -> laravel::Result<Response> {
    let Some(turn) = turns.take(user.id) else {
        return Ok(answer(
            StatusCode::TOO_MANY_REQUESTS,
            &json!({ "message": "Your last recording is still being written down. Try again in a moment." }),
        ));
    };

    let bytes = input.sound.bytes().await?;
    // Or the framework keeps it there until the request is over...
    tokio::fs::remove_file(input.sound.path()).await?;

    let Some(sound) = Sound::read(bytes, input.seconds) else {
        invalid!("sound" => "That isn’t a recording Nanocrew can read.");
    };

    let heard = voice::hear(&user, &Login::of(&session), sound, input.told.as_deref(), turn).await?;

    Ok(match heard {
        Ok(text) => Json(json!({ "text": text })).into_response(),
        Err(Unheard::Moved(listener)) => answer(
            StatusCode::CONFLICT,
            &json!({ "message": "Your voice would go somewhere else now, so it wasn't sent.", "listener": listener }),
        ),
        Err(Unheard::NotAdded { reason, can_add }) => answer(
            StatusCode::CONFLICT,
            &json!({ "message": reason, "in_settings": true, "language": can_add }),
        ),
        Err(Unheard::NotSetUp(reason)) => {
            answer(StatusCode::CONFLICT, &json!({ "message": reason, "in_settings": true }))
        }
        Err(Unheard::Failed(Failure {
            reason, in_settings, ..
        })) => answer(
            StatusCode::BAD_GATEWAY,
            &json!({ "message": reason, "in_settings": in_settings }),
        ),
    })
}

fn answer(status: StatusCode, body: &Value) -> Response {
    (status, Json(body)).into_response()
}
