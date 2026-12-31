use std::time::{Duration, Instant};

use laravel::db;
use laravel::model::{create, update};
use serde::Serialize;

use crate::models::{Memory, Nano, Person, User};
use crate::services::feed::{Audience, Feed, FeedEvent};
use crate::services::hidden;
use crate::services::imports::secrets;

/// How much one nano can keep, and how much a space's nanos can keep together.
pub(super) const MAX_CHARS: usize = 16_000;

/// Facts are short, so only the first look since a start takes any time: the patterns are put together then.
const TIME_TO_LOOK: Duration = Duration::from_secs(30);

/// How saving a memory went.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Saved {
    Done,
    /// It was there already, so nothing was added.
    Known,
    /// There's no room for it.
    Full,
    /// Someone changed it first.
    Stale,
}

/// Who writes a memory. A person, unless it says which nano did it for them.
#[derive(Clone, Copy, Debug)]
pub struct Author {
    pub person: Person,
    pub nano_id: Option<u64>,
    /// Whether it may be a stranger's words that nobody checked.
    pub unchecked: bool,
}

impl<T: Into<Person>> From<T> for Author {
    fn from(person: T) -> Self {
        Self {
            person: person.into(),
            nano_id: None,
            unchecked: false,
        }
    }
}

/// A memory, as a page shows it.
#[derive(Serialize)]
pub struct Card {
    #[serde(flatten)]
    memory: Memory,
    /// Who wrote it, or for whom a nano did, if that's someone other than whoever is looking.
    writer: Option<String>,
}

pub async fn cards(memories: Vec<Memory>, viewer: impl Into<Person>) -> laravel::Result<Vec<Card>> {
    let viewer = viewer.into();
    let ids: Vec<u64> = memories.iter().map(|memory| memory.writer_id).collect();
    let writers = User::query().filter(User::id.is_in(ids)).get().await?;

    Ok(memories
        .into_iter()
        .map(|memory| Card {
            writer: writers
                .iter()
                .find(|user| user.id == memory.writer_id && user.id != viewer.id())
                .map(|user| user.name.clone()),
            memory,
        })
        .collect())
}

/// What a nano remembers by itself, oldest first.
pub async fn own(nano: &Nano) -> laravel::Result<Vec<Memory>> {
    kept(nano.space_id, Some(nano.id)).await
}

/// What all of a space's nanos remember together, oldest first.
pub async fn shared(space_id: u64) -> laravel::Result<Vec<Memory>> {
    kept(space_id, None).await
}

async fn kept(space_id: u64, nano_id: Option<u64>) -> laravel::Result<Vec<Memory>> {
    Memory::query()
        .filter(Memory::space_id.eq(space_id))
        .filter(Memory::nano_id.eq(nano_id))
        .order_by(Memory::id.asc())
        .get()
        .await
}

/// Remember something, for one nano or for all in its space.
pub async fn save(
    space_id: u64,
    nano_id: Option<u64>,
    author: impl Into<Author>,
    text: &str,
) -> laravel::Result<Saved> {
    let (author, text) = (author.into(), text.trim());
    refuse_secrets(&author, text)?;

    let saved = db::transaction(async |_tx| {
        let mut kept = kept(space_id, nano_id).await?;

        if let Some(known) = kept.iter_mut().find(|memory| memory.text == text) {
            // Said again by someone who can vouch for it...
            if known.unchecked && !author.unchecked {
                update!(known {
                    unchecked: false,
                    writer_id: author.person.id(),
                    author_id: author.nano_id,
                    by_owner: author.nano_id.is_none(),
                })
                .await?;

                return Ok(Saved::Done);
            }

            // Whoever typed it wants it as it is, also if a nano had it before...
            if author.nano_id.is_none() && !known.by_owner {
                update!(known { settled: true }).await?;
            }

            return Ok(Saved::Known);
        }

        if chars(&kept) + text.chars().count() > MAX_CHARS {
            return Ok(Saved::Full);
        }

        create!(Memory {
            space_id: space_id,
            writer_id: author.person.id(),
            nano_id: nano_id,
            author_id: author.nano_id,
            by_owner: author.nano_id.is_none(),
            unchecked: author.unchecked,
            text: text,
        })
        .await?;

        Ok(Saved::Done)
    })
    .await?;

    announce(space_id, nano_id).await?;

    Ok(saved)
}

/// Give a new nano memories from another app, for its owner to read. Returns how many had no room.
pub async fn bring(nano: &Nano, person: impl Into<Person>, texts: &[&str]) -> laravel::Result<usize> {
    let person = person.into();

    let left_out = db::transaction(async |_tx| {
        let mut room = MAX_CHARS.saturating_sub(chars(&own(nano).await?));
        let mut left_out = 0;

        for text in texts {
            let Some(rest) = room.checked_sub(text.chars().count()) else {
                left_out += 1;

                continue;
            };

            room = rest;
            create!(Memory {
                space_id: nano.space_id,
                writer_id: person.id(),
                nano_id: Some(nano.id),
                by_owner: true,
                unchecked: true,
                text: *text,
            })
            .await?;
        }

        Ok(left_out)
    })
    .await?;

    announce(nano.space_id, Some(nano.id)).await?;

    Ok(left_out)
}

/// Rewrite a memory, unless it no longer says what the writer saw.
pub async fn correct(
    memory: &Memory,
    author: impl Into<Author>,
    seen: Option<&str>,
    text: &str,
) -> laravel::Result<Saved> {
    let (author, text) = (author.into(), text.trim());
    refuse_secrets(&author, text)?;

    let saved = db::transaction(async |_tx| {
        let mut memory = Memory::find_or_fail(memory.id).await?;

        if seen.is_some_and(|seen| seen.trim() != memory.text.trim()) {
            return Ok(Saved::Stale);
        }

        let (before, after) = (memory.text.chars().count(), text.chars().count());
        let kept = chars(&kept(memory.space_id, memory.nano_id).await?);

        // Making a memory shorter always helps, even when there's too much...
        if after > before && kept - before + after > MAX_CHARS {
            return Ok(Saved::Full);
        }

        update!(memory {
            text: text,
            writer_id: author.person.id(),
            author_id: author.nano_id,
            by_owner: author.nano_id.is_none(),
            unchecked: author.unchecked,
            settled: false,
        })
        .await?;

        Ok(Saved::Done)
    })
    .await?;

    announce(memory.space_id, memory.nano_id).await?;

    Ok(saved)
}

/// Delete a memory, unless it no longer says what the one asking saw.
pub async fn forget(memory: &Memory, seen: Option<&str>) -> laravel::Result<Saved> {
    let saved = db::transaction(async |_tx| {
        let memory = Memory::find_or_fail(memory.id).await?;

        if seen.is_some_and(|seen| seen.trim() != memory.text.trim()) {
            return Ok(Saved::Stale);
        }

        memory.delete().await?;

        Ok(Saved::Done)
    })
    .await?;

    announce(memory.space_id, memory.nano_id).await?;

    Ok(saved)
}

/// Keep keys and passwords out of what a nano writes. What a person types is theirs, so that stays as it is. The error
/// only says what kind of thing it was, because it ends up in the chat. `secretIn` in `lib/tools.ts` goes by its start.
fn refuse_secrets(author: &Author, text: &str) -> laravel::Result<()> {
    if author.nano_id.is_none() {
        return Ok(());
    }

    // Hidden characters could keep one from being found...
    let mut text = hidden::strip(text);
    let found = secrets::leave_out(&mut text, Instant::now() + TIME_TO_LOOK)
        .ok_or_else(|| laravel::abort_with(422, "Nothing was saved, because checking it took too long. Try again."))?;

    match found.first() {
        None => Ok(()),
        Some(kind) => Err(laravel::abort_with(
            422,
            format!(
                "Nothing was saved, because this seems to have {kind} in it, and those never go in your memory.{} \
                 Save the fact without it, if it's still worth keeping.",
                where_it_goes(kind)
            ),
        )),
    }
}

/// Where its owner can keep that instead. Not every secret has such a place.
fn where_it_goes(kind: &str) -> &'static str {
    match kind {
        secrets::PASSWORD => {
            " If it's for a website, your owner can save the login in Settings, under Keychain. Then you can sign in \
             with it, and never see it."
        }
        secrets::KEY => " If it's for an app or a service, your owner can connect that in Settings, under Apps.",
        secrets::CARD_NUMBER => " Your owner can save a payment card in Settings, under Keychain.",
        _ => "",
    }
}

/// Whether the shared memory has room for everything this nano remembers.
pub async fn fits_shared(nano: &Nano) -> laravel::Result<bool> {
    let moved = chars(&own(nano).await?);

    Ok(moved == 0 || moved + chars(&shared(nano.space_id).await?) <= MAX_CHARS)
}

pub(super) fn chars(memories: &[Memory]) -> usize {
    memories.iter().map(|memory| memory.text.chars().count()).sum()
}

pub(super) async fn announce(space_id: u64, nano_id: Option<u64>) -> laravel::Result<()> {
    db::after_commit(async move || {
        let feed = laravel::resolve::<Feed>().await?;

        match nano_id {
            Some(nano_id) => feed.publish(Audience::Space(space_id), FeedEvent::Changed { nano_id }),
            None => feed.space_changed(space_id),
        }

        Ok(())
    })
    .await
}
