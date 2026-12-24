use laravel::http::{Response, StatusCode, UploadedFile};
use laravel::prelude::*;
use laravel::validation::invalid;
use serde_json::json;

use crate::actions::voice::{self, Unheard};
use crate::models::User;
use crate::services::voice::listen::Sound;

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
    Valid(input): Valid<NewDictation>,
) -> laravel::Result<Response> {
    let Some(sound) = Sound::read(input.sound.bytes().await?, input.seconds) else {
        invalid!("sound" => "That isn’t a recording Nanocrew can read.");
    };

    Ok(match voice::hear(&user, sound, input.told.as_deref()).await? {
        Ok(text) => Json(json!({ "text": text })).into_response(),
        Err(Unheard::NotSetUp(reason)) => answer(StatusCode::CONFLICT, reason),
        Err(Unheard::Failed(reason)) => answer(StatusCode::BAD_GATEWAY, &reason),
    })
}

fn answer(status: StatusCode, reason: &str) -> Response {
    (status, Json(json!({ "message": reason }))).into_response()
}
