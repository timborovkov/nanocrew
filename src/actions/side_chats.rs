//! More chats with one nano, beside its main one.
//!
//! The main chat has no row here. So each of these can go without anything happening to that one, and whatever is
//! in no side chat is where it was before there were any.

use std::collections::{HashMap, HashSet};

use laravel::db;
use laravel::model::{create, update};
use laravel::time::Timestamp;
use serde::Serialize;

use crate::actions::crew::Status;
use crate::actions::groups::Refusal;
use crate::actions::nanos::open_conversation;
use crate::actions::uploads::Kept;
use crate::actions::{
    awaited_commands, chat_reads, coding_sessions, delegation, groups, own_commands, previews, runs, subagents, waiting,
};
use crate::config::services::WorkConfig;
use crate::models::{ChatId, Group, Nano, Person, Room, Run, RunStatus, SideChat, User};
use crate::services::feed::Feed;

/// How much of the first message becomes its name.
const TITLE_CHARS: usize = 48;

/// How many of each nano's chats the sidebar gets, those of whoever is looking first.
const MAX_LISTED: u64 = 100;

const STOP_FIRST: &str = "Stop what’s going on in this chat before you delete it.";

/// One of a nano's other chats, under it in the sidebar.
#[derive(Serialize)]
pub struct Entry {
    id: u64,
    title: String,
    status: Status,
    unread: bool,
    /// Whether whoever is looking opened it.
    is_own: bool,
    /// Who did, if that's someone else who's still there.
    opened_by: Option<String>,
    /// When someone last wrote there. None if nobody has, and then only whoever opened it gets it.
    used_at: Option<Timestamp>,
}

/// What the page of one says about it.
#[derive(Serialize)]
pub struct Shown {
    id: u64,
    title: String,
    is_own: bool,
    opened_by: Option<String>,
    /// Whether whoever is looking can delete it.
    may_delete: bool,
}

impl Entry {
    pub fn used_at(&self) -> Option<Timestamp> {
        self.used_at
    }
}

/// Whether people here can open more than one chat with a nano.
pub fn is_on() -> bool {
    laravel::config().section::<WorkConfig>().more_chats
}

/// Open another chat with a nano. One that this person opened before and never wrote in is as good as new.
pub async fn open(nano: &Nano, person: impl Into<Person>) -> laravel::Result<SideChat> {
    let person = person.into();

    if nano.archived_at.is_some() {
        return Err(laravel::abort_with(409, "This nano is archived. Restore it first."));
    }

    db::transaction(async |_tx| {
        let unused = SideChat::query()
            .filter(SideChat::nano_id.eq(nano.id))
            .filter(SideChat::user_id.eq(person.id()))
            .filter(SideChat::used_at.is_null())
            .first()
            .await?;

        if let Some(chat) = unused {
            return Ok(chat);
        }

        let conversation_id = laravel::str::uuid7().to_string();
        open_conversation(&Nano {
            conversation_id: conversation_id.clone(),
            ..nano.clone()
        })
        .await?;

        create!(SideChat {
            nano_id: nano.id,
            user_id: Some(person.id()),
            conversation_id: conversation_id,
        })
        .await
    })
    .await
}

pub async fn rename(chat: &mut SideChat, title: &str) -> laravel::Result<()> {
    update!(chat { title: title.trim() }).await?;

    tell(chat.nano_id).await
}

/// Where a nano's chat is: one of its others, or the main one if that isn't there or is another nano's.
pub async fn address(nano_id: u64, side_chat: Option<u64>) -> laravel::Result<String> {
    let chat = match side_chat {
        Some(id) => SideChat::find(id).await?.filter(|chat| chat.nano_id == nano_id),
        None => None,
    };

    Ok(chat.map_or(ChatId::Nano(nano_id), |chat| ChatId::Side(chat.id)).path())
}

/// Someone wrote in a chat. If it has no name yet, it gets one from that. Call it in the transaction that saves the
/// message.
pub async fn written(chat: ChatId, text: &str, files: &[Kept]) -> laravel::Result<()> {
    let ChatId::Side(id) = chat else { return Ok(()) };
    let mut chat = SideChat::find_or_fail(id).await?;

    if chat.title.is_empty() {
        update!(chat {
            title: title_of(text, files)
        })
        .await?;
    }

    update!(chat {
        used_at: Some(laravel::now().timestamp()),
    })
    .await
}

/// The first words of a message, or the name of the file it came with.
fn title_of(text: &str, files: &[Kept]) -> String {
    let words = previews::plain(text);
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    let name = files.first().map(|file| file.name.as_str());
    let whole = if words.is_empty() {
        name.unwrap_or("New chat")
    } else {
        &words
    };

    let Some((end, _)) = whole.char_indices().nth(TITLE_CHARS) else {
        return whole.to_owned();
    };
    // At the end of a word, unless the first one is that long...
    let end = whole[..end].rfind(' ').unwrap_or(end);

    format!("{}…", whole[..end].trim_end_matches([' ', ',', '.', ':', ';']))
}

/// Delete a chat with all that was said there. What the nano remembers, its files and its other chats stay.
pub async fn delete(chat: SideChat, person: impl Into<Person>) -> laravel::Result<Result<(), Refusal>> {
    let person = person.into();
    let nano = Nano::find_or_fail(chat.nano_id).await?;
    let room = Room::side(chat.id);

    // Before anything of someone else's ends for it...
    if is_busy(&nano, room, person, true).await? {
        return Ok(Err(STOP_FIRST.to_owned()));
    }

    subagents::make_way(&nano, Some(room), person).await?;

    let deleted = db::transaction(async |_tx| {
        if is_busy(&nano, room, person, false).await? {
            return Ok(Err(STOP_FIRST.to_owned()));
        }

        let mut left = runs::unfinished(vec![nano.id]).await?;
        left.retain(|run| run.room == room);
        let mut chains: Vec<String> = left.into_iter().map(|run| run.chain).collect();
        let asked = delegation::open_from(&nano, room).await?;
        chains.extend(asked.into_iter().map(|exchange| exchange.chain));
        chains.extend(awaited_commands::chains_in(&nano, room).await?);
        chains.extend(own_commands::chains_in(&nano, room).await?);

        let mut aftermath = delegation::stop(chains).await?;
        aftermath.add(coding_sessions::leave(&nano, room).await?);
        // Its messages say whether the nano used its browser, and they go too...
        waiting::browser_taken(&nano).await?;
        subagents::forget(&nano, Some(room)).await?;
        groups::forget_conversation(&chat.conversation_id).await?;
        chat.delete().await?;

        Ok(Ok(aftermath))
    })
    .await?;

    match deleted {
        Ok(aftermath) => aftermath.carry_out().await?,
        Err(refusal) => return Ok(Err(refusal)),
    }

    tell(nano.id).await?;

    Ok(Ok(()))
}

/// Whether a nano is at work in a chat, or has something left to do there that this person can stop. `clears` is for
/// before others' subagents make way.
async fn is_busy(nano: &Nano, room: Room, person: Person, clears: bool) -> laravel::Result<bool> {
    let has_runs = runs::unfinished(vec![nano.id]).await?.iter().any(|run| {
        let is_own = Person::from(run) == person;
        let makes_way = clears && run.subagent_id.is_some() && !is_own;

        run.room == room && !makes_way && (run.status == RunStatus::Running || is_own)
    });

    Ok(has_runs
        || !delegation::open_for(nano, room, person).await?.is_empty()
        || awaited_commands::has_any(nano, room, person).await?
        || own_commands::has_any(nano, room, person).await?
        || coding_sessions::has_any(nano, room, person).await?)
}

/// Forget what was said in all of a nano's side chats, because it's being deleted. The rows go with it.
pub async fn forget_all(nano: &Nano) -> laravel::Result<()> {
    for chat in SideChat::query().filter(SideChat::nano_id.eq(nano.id)).get().await? {
        groups::forget_conversation(&chat.conversation_id).await?;
    }

    Ok(())
}

/// Someone leaves a space. What they opened there stays for the others, unless nobody ever wrote in it. Call it in
/// the transaction that takes them out.
pub async fn leave(person: Person, nanos: &[Nano]) -> laravel::Result<()> {
    let ids: Vec<u64> = nanos.iter().map(|nano| nano.id).collect();
    let theirs = SideChat::query()
        .filter(SideChat::nano_id.is_in(ids))
        .filter(SideChat::user_id.eq(person.id()))
        .get()
        .await?;

    for mut chat in theirs {
        if chat.used_at.is_none() {
            groups::forget_conversation(&chat.conversation_id).await?;
            chat.delete().await?;
        } else {
            update!(chat { user_id: None::<u64> }).await?;
        }
    }

    Ok(())
}

/// All of a nano's own chats, its main one first.
pub async fn rooms(nano: &Nano) -> laravel::Result<Vec<Room>> {
    let others = of(nano.id).await?.into_iter().map(Room::side);

    Ok(std::iter::once(Room::MAIN).chain(others).collect())
}

/// The side chats of a nano.
pub async fn of(nano_id: u64) -> laravel::Result<Vec<u64>> {
    SideChat::query()
        .filter(SideChat::nano_id.eq(nano_id))
        .order_by(SideChat::id.asc())
        .pluck(SideChat::id)
        .await
}

/// The nano that someone talks to alone in this chat, loaded for it. None if the chat is gone, or isn't one of a
/// nano's own.
pub async fn nano_in(chat: ChatId) -> laravel::Result<Option<Nano>> {
    let nano = match chat {
        ChatId::Nano(id) => Nano::find(id).await?,
        ChatId::Side(id) => match SideChat::find(id).await? {
            Some(chat) => Nano::find(chat.nano_id).await?,
            None => None,
        },
        ChatId::Group(_) | ChatId::Subagent(_) | ChatId::Guest(_) => None,
    };

    match nano {
        Some(nano) => groups::present(&nano, chat).await,
        None => Ok(None),
    }
}

/// What to call a chat next to the name of its nano. The main one needs none.
pub async fn name_of(room: Room) -> laravel::Result<Option<String>> {
    if let Some(id) = room.in_group() {
        return Ok(Group::find(id).await?.map(|group| group.name));
    }

    match room.in_side() {
        Some(id) => Ok(SideChat::find(id).await?.map(|chat| format!("“{}”", chat.title))),
        None => Ok(None),
    }
}

#[derive(db::FromRow)]
struct Row {
    id: u64,
    nano_id: u64,
    title: String,
    user_id: Option<u64>,
    opened_by: Option<String>,
    used_at: Option<Timestamp>,
}

/// The side chats with these nanos that someone wrote in. An empty one is only for whoever opened it.
pub async fn used_with(nano_ids: Vec<u64>) -> laravel::Result<Vec<SideChat>> {
    if !is_on() {
        return Ok(Vec::new());
    }

    SideChat::query()
        .filter(SideChat::nano_id.is_in(nano_ids))
        .filter(SideChat::used_at.is_not_null())
        .get()
        .await
}

/// The side chats of all nanos in a space by their nano: those of whoever is looking first, and the latest first.
pub async fn listed(space_id: u64, unfinished: &[Run], viewer: Person) -> laravel::Result<HashMap<u64, Vec<Entry>>> {
    if !is_on() {
        return Ok(HashMap::new());
    }

    let viewer_id = viewer.id();
    let rows: Vec<Row> = db::query!(
        "SELECT id, nano_id, title, user_id, opened_by, used_at FROM (
            SELECT side_chats.*, users.name AS opened_by, ROW_NUMBER() OVER (
                PARTITION BY side_chats.nano_id
                ORDER BY side_chats.user_id IS {viewer_id} DESC, side_chats.used_at IS NULL DESC,
                    side_chats.used_at DESC, side_chats.id DESC
            ) AS place
            FROM side_chats
            JOIN nanos ON nanos.id = side_chats.nano_id AND nanos.archived_at IS NULL
            LEFT JOIN users ON users.id = side_chats.user_id
            WHERE nanos.space_id = {space_id} AND (side_chats.used_at IS NOT NULL OR side_chats.user_id = {viewer_id})
        ) WHERE place <= {MAX_LISTED} ORDER BY nano_id, place"
    )
    .select_as()
    .await?;

    let unread = if rows.is_empty() {
        HashSet::new()
    } else {
        chat_reads::unread_side_chats(space_id, viewer).await?
    };
    let mut chats: HashMap<u64, Vec<Entry>> = HashMap::new();

    for row in rows {
        let here = unfinished
            .iter()
            .filter(|run| run.is_nanos_own() && run.room == Room::side(row.id));
        let is_own = row.user_id == Some(viewer_id);

        chats.entry(row.nano_id).or_default().push(Entry {
            id: row.id,
            title: row.title,
            status: Status::of(here, viewer),
            unread: unread.contains(&row.id),
            is_own,
            opened_by: row.opened_by.filter(|_| !is_own),
            used_at: row.used_at,
        });
    }

    Ok(chats)
}

/// What a chat's own page says about it.
pub async fn shown(chat: &SideChat, viewer: Person, may_delete: bool) -> laravel::Result<Shown> {
    let is_own = chat.user_id == Some(viewer.id());
    let opened_by = match chat.user_id {
        Some(id) if !is_own => User::find(id).await?.map(|user| user.name),
        _ => None,
    };

    Ok(Shown {
        id: chat.id,
        title: chat.title.clone(),
        is_own,
        opened_by,
        may_delete,
    })
}

/// The sidebar of everyone in the space reads its chats again.
async fn tell(nano_id: u64) -> laravel::Result<()> {
    if let Some(nano) = Nano::find(nano_id).await? {
        laravel::resolve::<Feed>().await?.changed(&nano);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str) -> Kept {
        Kept {
            name: name.to_owned(),
            media_type: "application/pdf".to_owned(),
            size: 1,
            path: String::new(),
        }
    }

    #[test]
    fn a_chat_is_named_after_what_was_written_first() {
        assert_eq!(title_of("  Plan my\n trip ", &[]), "Plan my trip");
        assert_eq!(title_of("", &[file("Bill.pdf")]), "Bill.pdf");
        assert_eq!(title_of("", &[]), "New chat");
    }

    #[test]
    fn a_long_name_ends_with_a_whole_word() {
        let title = title_of(
            "Please look through last month’s invoices, and tell me which are late",
            &[],
        );

        assert_eq!(title, "Please look through last month’s invoices, and…");
        assert_eq!(title_of(&"é".repeat(60), &[]).chars().count(), TITLE_CHARS + 1);
    }
}
