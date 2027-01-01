use laravel::http::UploadedFile;
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;

use crate::actions::devices::Login;
use crate::actions::message_queue::{self, Words};
use crate::actions::replies::{self, Answer, Within};
use crate::actions::{goals, runs, uploads};
use crate::models::{ChatId, Nano, NanoPolicy, User};

/// Room for four files of the largest size, and the message.
pub const MAX_REQUEST_MEGABYTES: usize = 42;

#[laravel::input]
#[validate(authorize(NanoPolicy::manage, route))]
pub struct NewMessage {
    #[validate(max_length(20000))]
    pub message: Option<String>,
    #[validate(
        max_items(4).message("Send at most :max files at a time."),
        max_kilobytes(10240).message("Each file can be up to 10 MB.")
    )]
    #[serde(default)]
    pub files: Vec<UploadedFile>,
    /// The messages in this chat that it answers, each with what they wrote under it.
    #[validate(max_items(20).message("One message can answer up to :max others."))]
    #[serde(default)]
    pub replies: Vec<Answer>,
    /// It waits until the work that's going on is done.
    pub queued: Option<bool>,
    /// The nano keeps at it until it's done, however long that takes.
    pub keep_at_it: Option<bool>,
    /// They said it in a voice chat, so there are only words.
    pub spoken: Option<bool>,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    session: Session,
    Valid(input): Valid<NewMessage>,
) -> laravel::Result<Redirect> {
    if !uploads::fit(&nano, &input.files).await? {
        invalid!("files" => "This chat has no room for more files. All the files in it can be up to 1 GB together.");
    }

    let message = input.message.unwrap_or_default();
    let written = match replies::read(Within::Nano(&nano), &input.replies, &message).await? {
        Ok(written) => written,
        Err((field, problem)) => invalid!(field.as_str() => problem),
    };
    let message = written.text.as_str();

    if message.is_empty() && input.files.is_empty() {
        invalid!("message" => "Write a message or add a file.");
    }

    if input.spoken == Some(true) && message.trim().is_empty() {
        invalid!("message" => "Say something first.");
    }

    if input.keep_at_it == Some(true) {
        if message.trim().is_empty() {
            invalid!("message" => "Write what to keep at.");
        }

        if goals::open(nano.id, &user).await?.is_some() {
            invalid!("message" => "This nano keeps at something else already. End that first.");
        }

        runs::on_heap(|| runs::enqueue_reply(&nano, &user, &written, &input.files, true)).await?;
    } else if input.queued == Some(true) {
        let words = Words {
            text: message,
            files: &input.files,
            replies: &written.replies,
            ..Words::default()
        };

        if let Err(refusal) = message_queue::add(ChatId::Nano(nano.id), &user, &Login::of(&session), &words).await? {
            invalid!("message" => refusal);
        }
    } else if input.spoken == Some(true) {
        runs::enqueue_spoken(&nano, &user, message).await?;
    } else {
        runs::on_heap(|| runs::enqueue_reply(&nano, &user, &written, &input.files, false)).await?;
    }

    Ok(Redirect::back())
}
