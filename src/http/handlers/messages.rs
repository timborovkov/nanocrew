use laravel::http::UploadedFile;
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;

use crate::actions::devices::Login;
use crate::actions::message_queue::{self, Words};
use crate::actions::replies::{self, Answer, Within, Written};
use crate::actions::{goals, runs, side_chats, uploads};
use crate::models::{ChatId, Nano, NanoPolicy, Room, SideChat, SideChatPolicy, User};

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

/// The same, for another chat with a nano. What it keeps at and what someone says in a voice chat are only in its main
/// one so far.
#[laravel::input]
#[validate(authorize(SideChatPolicy::manage, route))]
pub struct NewSideChatMessage {
    #[validate(max_length(20000))]
    pub message: Option<String>,
    #[validate(
        max_items(4).message("Send at most :max files at a time."),
        max_kilobytes(10240).message("Each file can be up to 10 MB.")
    )]
    #[serde(default)]
    pub files: Vec<UploadedFile>,
    #[validate(max_items(20).message("One message can answer up to :max others."))]
    #[serde(default)]
    pub replies: Vec<Answer>,
    pub queued: Option<bool>,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    session: Session,
    Valid(input): Valid<NewMessage>,
) -> laravel::Result<Redirect> {
    let written = read(&nano, &input.files, &input.replies, input.message.unwrap_or_default()).await?;
    let message = written.text.as_str();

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

        runs::on_heap(|| runs::enqueue_reply(&nano, Room::MAIN, &user, &written, &input.files, true)).await?;
    } else if input.queued == Some(true) {
        queue(ChatId::Nano(nano.id), &user, &session, &input.files, &written).await?;
    } else if input.spoken == Some(true) {
        runs::enqueue_spoken(&nano, &user, message).await?;
    } else {
        runs::on_heap(|| runs::enqueue_reply(&nano, Room::MAIN, &user, &written, &input.files, false)).await?;
    }

    Ok(Redirect::back())
}

pub async fn side_chat(
    Authenticated(user): Authenticated<User>,
    chat: SideChat,
    session: Session,
    Valid(input): Valid<NewSideChatMessage>,
) -> laravel::Result<Redirect> {
    let (chat, room) = (ChatId::Side(chat.id), Room::side(chat.id));
    let nano = side_chats::nano_in(chat).await?.ok_or_else(|| laravel::abort(404))?;
    let written = read(&nano, &input.files, &input.replies, input.message.unwrap_or_default()).await?;

    if input.queued == Some(true) {
        queue(chat, &user, &session, &input.files, &written).await?;
    } else {
        runs::on_heap(|| runs::enqueue_reply(&nano, room, &user, &written, &input.files, false)).await?;
    }

    Ok(Redirect::back())
}

/// What someone wrote in the chat this nano is loaded for, or what's wrong with it.
async fn read(nano: &Nano, files: &[UploadedFile], answers: &[Answer], message: String) -> laravel::Result<Written> {
    if !uploads::fit(nano, files).await? {
        invalid!("files" => "This chat has no room for more files. All the files in it can be up to 1 GB together.");
    }

    let written = match replies::read(Within::Nano(nano), answers, &message).await? {
        Ok(written) => written,
        Err((field, problem)) => invalid!(field.as_str() => problem),
    };

    if written.text.is_empty() && files.is_empty() {
        invalid!("message" => "Write a message or add a file.");
    }

    Ok(written)
}

async fn queue(
    chat: ChatId,
    user: &User,
    session: &Session,
    files: &[UploadedFile],
    written: &Written,
) -> laravel::Result<()> {
    let words = Words {
        text: &written.text,
        files,
        replies: &written.replies,
        ..Words::default()
    };

    if let Err(refusal) = message_queue::add(chat, user, &Login::of(session), &words).await? {
        invalid!("message" => refusal);
    }

    Ok(())
}
