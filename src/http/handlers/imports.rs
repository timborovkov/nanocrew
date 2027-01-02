use std::collections::HashSet;

use laravel::http::UploadedFile;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::actions::audit;
use crate::actions::devices::Login;
use crate::actions::imports::{self, Outcome, Preview};
use crate::actions::spaces;
use crate::models::{Did, User};
use crate::services::imports::{ASSISTANT_PROMPT, File, Found, Source, grok_bot};

/// Room for the largest files, and what comes with them.
pub const MAX_REQUEST_MEGABYTES: usize = 21;

/// Files from another app. A reply someone pasted is one too.
#[laravel::input]
#[validate(authenticated)]
pub struct Sent {
    /// The space the page was showing, which may not be the one they opened last.
    pub space_id: u64,
    pub from: Source,
    #[validate(
        required,
        max_items(20).message("Send up to 20 files at a time, or one .zip with all of them."),
        max_kilobytes(10240).message("Each file can be up to 10 MB.")
    )]
    pub files: Vec<UploadedFile>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct NewImport {
    pub space_id: u64,
    pub from: Source,
    #[validate(
        required,
        max_items(20).message("Send up to 20 files at a time, or one .zip with all of them."),
        max_kilobytes(10240).message("Each file can be up to 10 MB.")
    )]
    pub files: Vec<UploadedFile>,
    /// What comes over, by the IDs from the preview, with commas between them.
    #[validate(required, max_length(1000000))]
    pub chosen: String,
    /// The bots whose instructions they had in front of them, all of it.
    #[validate(max_length(1000))]
    pub read: Option<String>,
    /// What was on the page.
    #[validate(required, max_length(100))]
    pub seen: String,
    #[validate(required, max_length(100))]
    pub key: String,
}

pub async fn create() -> laravel::Result<Page> {
    Ok(inertia::render(
        "Nanos/Import",
        props! {
            prompts => serde_json::json!({ "grok_bot": grok_bot::PROMPT, "assistant": ASSISTANT_PROMPT }),
        },
    ))
}

/// Show what's in some files. Nothing is saved.
pub async fn preview(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<Sent>,
) -> laravel::Result<Json<Preview>> {
    laravel::abort_unless(spaces::role(&user, input.space_id).await?.is_some(), 404)?;

    let found = read(&user, &input.files, input.from).await?;

    Ok(Json(imports::preview(input.space_id, found).await?))
}

/// Make nanos of what they chose. The page keeps the files, so they're sent and read again.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(input): Valid<NewImport>,
) -> laravel::Result<Json<Outcome>> {
    laravel::abort_unless(spaces::role(&user, input.space_id).await?.is_some(), 404)?;

    let found = read(&user, &input.files, input.from).await?;

    if found.fingerprint() != input.seen {
        invalid!(files => "Something changed since you looked at this. Start over and read the files again.");
    }

    let chosen: HashSet<String> = input.chosen.split(',').map(str::to_owned).collect();
    let read: HashSet<&str> = input.read.as_deref().unwrap_or_default().split(',').collect();

    // From here on they count as the words of whoever imports them...
    let unread = found
        .bots
        .iter()
        .find(|bot| chosen.contains(&bot.id) && bot.is_cut_short() && !read.contains(bot.id.as_str()));

    if let Some(bot) = unread {
        invalid!(files => format!("Open all instructions of {} first.", bot.name));
    }

    let outcome = imports::make(&user, Login::of(&session), input.space_id, found, chosen, input.key).await?;

    audit::by(&user, Did::Imported).in_space(input.space_id).save().await?;

    Ok(Json(outcome))
}

async fn read(user: &User, uploads: &[UploadedFile], from: Source) -> laravel::Result<Found> {
    match imports::read(user, load(uploads), from).await? {
        Ok(found) => Ok(found),
        Err(reason) => invalid!(files => reason),
    }
}

async fn load(uploads: &[UploadedFile]) -> laravel::Result<Vec<File>> {
    let mut files = Vec::with_capacity(uploads.len());

    for upload in uploads {
        files.push(File {
            name: upload.client_name().to_owned(),
            bytes: upload.bytes().await?.to_vec(),
        });
    }

    Ok(files)
}
