use laravel::http::UploadedFile;
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;

use crate::actions::devices::Login;
use crate::actions::message_queue::{self, Words};
use crate::actions::{goals, replies, runs, uploads};
use crate::models::{ChatId, Nano, NanoPolicy, Trigger, User};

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
    /// The key of the message in this chat that it answers.
    #[validate(max_length(60))]
    pub reply_to: Option<String>,
    /// The words in that message that it's about, if they picked some.
    #[validate(max_length(8000))]
    pub reply_part: Option<String>,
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
    let original = match &input.reply_to {
        Some(key) => replies::find(&nano, key).await?,
        None => None,
    };

    if input.reply_to.is_some() && original.is_none() {
        invalid!("reply_to" => "The message you answered isn’t in this chat any more.");
    }

    let part = input.reply_part.as_deref();

    if let (Some(original), Some(part)) = (&original, part)
        && !original.holds(part)
    {
        invalid!("reply_part" => "The words you picked aren’t in that message. Select them again.");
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

        runs::enqueue_goal(&nano, &user, &message, &input.files).await?;
    } else if input.queued == Some(true) {
        let words = Words {
            text: &message,
            files: &input.files,
            reply_to: input.reply_to.as_deref(),
            reply_part: part,
            ..Words::default()
        };

        if let Err(refusal) = message_queue::add(ChatId::Nano(nano.id), &user, &Login::of(&session), &words).await? {
            invalid!("message" => refusal);
        }
    } else if input.spoken == Some(true) {
        runs::enqueue_spoken(&nano, &user, &message).await?;
    } else if let Some(original) = original {
        runs::enqueue_reply(&nano, &user, &message, &input.files, &original, part).await?;
    } else {
        runs::enqueue_with_files(&nano, &user, Trigger::Message, &message, &input.files).await?;
    }

    Ok(Redirect::back())
}
