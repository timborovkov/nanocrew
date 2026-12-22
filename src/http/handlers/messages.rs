use laravel::http::UploadedFile;
use laravel::prelude::*;

use crate::actions::{runs, uploads};
use crate::models::{Nano, NanoPolicy, Trigger};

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

pub async fn store(nano: Nano, Valid(input): Valid<NewMessage>) -> laravel::Result<Redirect> {
    if !uploads::fit(&nano, &input.files).await? {
        // Not a form error, because the page may have moved on by now, and those only show there...
        return Err(laravel::abort_with(
            413,
            "This nano has no room for more files. All of them together can be up to 1 GB.",
        ));
    }

    let message = input.message.unwrap_or_default();

    runs::enqueue_with_files(&nano, Trigger::Message, &message, &input.files).await?;

    Ok(Redirect::back())
}
