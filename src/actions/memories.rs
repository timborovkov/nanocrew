use laravel::db;
use laravel::model::{create, update};

use crate::models::{Memory, Nano};
use crate::services::feed::Feed;

/// How much one nano can keep, and how much all of a person's nanos can keep together.
const MAX_CHARS: usize = 16_000;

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

/// Who writes a memory. The owner, unless it says which nano.
#[derive(Clone, Copy, Debug, Default)]
pub struct Author {
    pub nano_id: Option<u64>,
    /// Whether it may be a stranger's words that nobody checked.
    pub unchecked: bool,
}

impl From<Option<u64>> for Author {
    fn from(nano_id: Option<u64>) -> Self {
        Self {
            nano_id,
            unchecked: false,
        }
    }
}

/// What a nano remembers by itself, oldest first.
pub async fn own(nano: &Nano) -> laravel::Result<Vec<Memory>> {
    kept(nano.user_id, Some(nano.id)).await
}

/// What all of a person's nanos remember together, oldest first.
pub async fn shared(user_id: u64) -> laravel::Result<Vec<Memory>> {
    kept(user_id, None).await
}

async fn kept(user_id: u64, nano_id: Option<u64>) -> laravel::Result<Vec<Memory>> {
    Memory::query()
        .filter(Memory::user_id.eq(user_id))
        .filter(Memory::nano_id.eq(nano_id))
        .order_by(Memory::id.asc())
        .get()
        .await
}

/// Remember something, for one nano or for all of a person's nanos. An author of `None` means the owner.
pub async fn save(user_id: u64, nano_id: Option<u64>, author: impl Into<Author>, text: &str) -> laravel::Result<Saved> {
    let (author, text) = (author.into(), text.trim());

    let saved = db::transaction(async |_tx| {
        let mut kept = kept(user_id, nano_id).await?;

        if let Some(known) = kept.iter_mut().find(|memory| memory.text == text) {
            // Said again by someone who can vouch for it...
            if known.unchecked && !author.unchecked {
                update!(known {
                    unchecked: false,
                    author_id: author.nano_id,
                    by_owner: author.nano_id.is_none(),
                })
                .await?;

                return Ok(Saved::Done);
            }

            return Ok(Saved::Known);
        }

        if chars(&kept) + text.chars().count() > MAX_CHARS {
            return Ok(Saved::Full);
        }

        create!(Memory {
            user_id: user_id,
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

    announce(user_id, nano_id).await?;

    Ok(saved)
}

/// Rewrite a memory, unless it no longer says what the writer saw. An author of `None` means the owner.
pub async fn correct(
    memory: &Memory,
    author: impl Into<Author>,
    seen: Option<&str>,
    text: &str,
) -> laravel::Result<Saved> {
    let (author, text) = (author.into(), text.trim());

    let saved = db::transaction(async |_tx| {
        let mut memory = Memory::find_or_fail(memory.id).await?;

        if seen.is_some_and(|seen| seen.trim() != memory.text.trim()) {
            return Ok(Saved::Stale);
        }

        let (before, after) = (memory.text.chars().count(), text.chars().count());
        let kept = chars(&kept(memory.user_id, memory.nano_id).await?);

        // Making a memory shorter always helps, even when there's too much...
        if after > before && kept - before + after > MAX_CHARS {
            return Ok(Saved::Full);
        }

        update!(memory {
            text: text,
            author_id: author.nano_id,
            by_owner: author.nano_id.is_none(),
            unchecked: author.unchecked,
        })
        .await?;

        Ok(Saved::Done)
    })
    .await?;

    announce(memory.user_id, memory.nano_id).await?;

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

    announce(memory.user_id, memory.nano_id).await?;

    Ok(saved)
}

/// Whether the shared memory has room for everything this nano remembers.
pub async fn fits_shared(nano: &Nano) -> laravel::Result<bool> {
    let moved = chars(&own(nano).await?);

    Ok(moved == 0 || moved + chars(&shared(nano.user_id).await?) <= MAX_CHARS)
}

fn chars(memories: &[Memory]) -> usize {
    memories.iter().map(|memory| memory.text.chars().count()).sum()
}

async fn announce(user_id: u64, nano_id: Option<u64>) -> laravel::Result<()> {
    let feed = laravel::resolve::<Feed>().await?;

    match nano_id {
        Some(nano_id) => feed.changed(user_id, nano_id),
        None => feed.shared_changed(user_id),
    }

    Ok(())
}
