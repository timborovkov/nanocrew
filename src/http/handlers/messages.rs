use laravel::http::UploadedFile;
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::{runs, uploads};
use crate::models::{Nano, NanoPolicy, Trigger, User};

/// Room for four files of the largest size, and the message.
pub const MAX_REQUEST_MEGABYTES: usize = 42;

#[laravel::input]
#[validate(authorize(NanoPolicy::manage, route))]
pub struct NewMessage {
    #[validate(required_without(files), max_length(20000))]
    pub message: Option<String>,
    #[validate(
        max_items(4).message("Send at most :max files at a time."),
        max_kilobytes(10240).message("Each file can be up to 10 MB.")
    )]
    #[serde(default)]
    pub files: Vec<UploadedFile>,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    Valid(input): Valid<NewMessage>,
) -> laravel::Result<Redirect> {
    if !uploads::fit(&nano, &input.files).await? {
        invalid!("files" => "This chat has no room for more files. All the files in it can be up to 1 GB together.");
    }

    let message = input.message.unwrap_or_default();

    runs::enqueue_with_files(&nano, &user, Trigger::Message, &message, &input.files).await?;

    Ok(Redirect::back())
}
