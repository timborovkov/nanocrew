//! What someone hasn't read yet of what their nanos wrote.

use std::collections::HashSet;

use laravel::db;
use laravel::model::create;
use laravel::time::Timestamp;

use crate::actions::groups;
use crate::actions::messaging::answers;
use crate::models::{ChatId, ChatRead, Nano, Person, Run, RunStatus, SideChat};
use crate::services::feed::{Audience, Feed, FeedEvent};

/// The nanos of a space that finished something in their main chat since this person last looked: they said
/// something, or work for this person ended with news (`has_news`). What they say while they're still at it doesn't
/// count yet, nor does what they do by themselves once a chat is quiet.
pub async fn unread_nanos(space_id: u64, person: impl Into<Person>) -> laravel::Result<HashSet<u64>> {
    let user_id = person.into().id();
    let ids: Vec<(u64,)> = db::query!(
        "SELECT nanos.id FROM nanos
        JOIN space_members ON space_members.space_id = nanos.space_id AND space_members.user_id = {user_id}
        LEFT JOIN chat_reads ON chat_reads.nano_id = nanos.id AND chat_reads.user_id = {user_id}
        WHERE nanos.space_id = {space_id} AND nanos.archived_at IS NULL AND (
            COALESCE((
                SELECT messages.created_at FROM agent_conversation_messages AS messages
                LEFT JOIN runs ON runs.id = json_extract(messages.meta, '$.run_id')
                WHERE messages.conversation_id = nanos.conversation_id
                    AND json_extract(messages.meta, '$.quiet') IS NULL
                    AND messages.role = 'assistant'
                    AND TRIM(messages.content, ' .*_`~#>' || char(10)) NOT IN ('', 'NO_RESPONSE')
                    AND COALESCE(runs.status, '') NOT IN ('queued', 'running', 'waiting')
                    AND COALESCE(runs.trigger, '') NOT IN ('learning', 'work_report')
                ORDER BY messages.id DESC LIMIT 1
            ), '') > COALESCE(chat_reads.read_at, space_members.created_at)
            OR EXISTS (
                SELECT 1 FROM runs
                WHERE runs.user_id = {user_id} AND runs.nano_id = nanos.id AND runs.group_id IS NULL
                    AND runs.side_chat_id IS NULL AND runs.guest_id IS NULL
                    AND runs.news_at > COALESCE(chat_reads.read_at, space_members.created_at)
            )
        )"
    )
    .select_as()
    .await?;

    Ok(ids.into_iter().map(|(id,)| id).collect())
}

/// The same for the other chats people opened with them. What a nano writes in one that someone else opened only stands
/// out for whoever has looked at it before, or every chat of a colleague would stand out.
pub async fn unread_side_chats(space_id: u64, person: impl Into<Person>) -> laravel::Result<HashSet<u64>> {
    let user_id = person.into().id();
    let ids: Vec<(u64,)> = db::query!(
        "SELECT side_chats.id FROM side_chats
        JOIN nanos ON nanos.id = side_chats.nano_id
        JOIN space_members ON space_members.space_id = nanos.space_id AND space_members.user_id = {user_id}
        LEFT JOIN chat_reads ON chat_reads.side_chat_id = side_chats.id AND chat_reads.user_id = {user_id}
        WHERE nanos.space_id = {space_id} AND nanos.archived_at IS NULL AND side_chats.used_at IS NOT NULL AND (
            ((side_chats.user_id = {user_id} OR chat_reads.id IS NOT NULL) AND COALESCE((
                SELECT messages.created_at FROM agent_conversation_messages AS messages
                LEFT JOIN runs ON runs.id = json_extract(messages.meta, '$.run_id')
                WHERE messages.conversation_id = side_chats.conversation_id
                    AND json_extract(messages.meta, '$.quiet') IS NULL
                    AND messages.role = 'assistant'
                    AND TRIM(messages.content, ' .*_`~#>' || char(10)) NOT IN ('', 'NO_RESPONSE')
                    AND COALESCE(runs.status, '') NOT IN ('queued', 'running', 'waiting')
                    AND COALESCE(runs.trigger, '') NOT IN ('learning', 'work_report')
                ORDER BY messages.id DESC LIMIT 1
            ), '') > COALESCE(chat_reads.read_at, space_members.created_at))
            OR EXISTS (
                SELECT 1 FROM runs
                WHERE runs.user_id = {user_id} AND runs.side_chat_id = side_chats.id AND runs.guest_id IS NULL
                    AND runs.news_at > COALESCE(chat_reads.read_at, space_members.created_at)
            )
        )"
    )
    .select_as()
    .await?;

    Ok(ids.into_iter().map(|(id,)| id).collect())
}

/// The groups of a space where a nano wrote something since this person last looked, or work for them ended with news.
pub async fn unread_groups(space_id: u64, person: impl Into<Person>) -> laravel::Result<HashSet<u64>> {
    let user_id = person.into().id();
    let ids: Vec<(u64,)> = db::query!(
        "SELECT groups.id FROM groups
        JOIN space_members ON space_members.space_id = groups.space_id AND space_members.user_id = {user_id}
        LEFT JOIN chat_reads ON chat_reads.group_id = groups.id AND chat_reads.user_id = {user_id}
        WHERE groups.space_id = {space_id} AND (
            (
                SELECT messages.created_at FROM group_messages AS messages
                WHERE messages.group_id = groups.id AND messages.author IS NOT NULL
                ORDER BY messages.id DESC LIMIT 1
            ) > COALESCE(chat_reads.read_at, space_members.created_at)
            OR EXISTS (
                SELECT 1 FROM runs
                WHERE runs.user_id = {user_id} AND runs.group_id = groups.id
                    AND runs.news_at > COALESCE(chat_reads.read_at, space_members.created_at)
            )
        )"
    )
    .select_as()
    .await?;

    Ok(ids.into_iter().map(|(id,)| id).collect())
}

/// Whether a run ends with something for its person that no message says: it failed, or it left a question, a page or
/// a picture without a word. Call it in the transaction that ends the run.
pub async fn has_news(run: &Run, nano: &Nano, status: RunStatus, said: &str) -> laravel::Result<bool> {
    if !run.is_nanos_own() || run.trigger.looks_back() {
        return Ok(false);
    }

    if status != RunStatus::Completed {
        return Ok(status == RunStatus::Failed);
    }

    if !said.trim().is_empty() && !groups::is_pass(said) {
        return Ok(false);
    }

    let Some(nano) = groups::present(nano, run.chat()).await? else {
        return Ok(false);
    };
    let has_picture = answers::returned(&nano, run.id, 0)
        .await?
        .iter()
        .any(|result| result.name == "make_picture" && !result.failed);

    Ok(has_picture || !answers::made(&nano, run.id, 0).await?.is_empty())
}

/// This person has a chat in front of them. If it stood out, their other pages hear that it's read. The time is saved
/// either way, or what they read while the nano was still at it would stand out once it's done.
pub async fn read(chat: ChatId, space_id: u64, person: impl Into<Person>) -> laravel::Result<()> {
    let person = person.into();
    let user_id = person.id();
    let now = Timestamp::from(laravel::now());
    let feed = laravel::resolve::<Feed>().await?;

    match chat {
        ChatId::Nano(id) => {
            let stood_out = unread_nanos(space_id, person).await?.contains(&id);

            ChatRead::update_or_create(
                ChatRead::user_id.eq(user_id) & ChatRead::nano_id.eq(id),
                create!(ChatRead { read_at: now, .. }),
            )
            .await?;

            if stood_out {
                feed.publish(Audience::Person(person), FeedEvent::Changed { nano_id: id });
            }
        }
        ChatId::Side(id) => {
            let stood_out = unread_side_chats(space_id, person).await?.contains(&id);

            ChatRead::update_or_create(
                ChatRead::user_id.eq(user_id) & ChatRead::side_chat_id.eq(id),
                create!(ChatRead { read_at: now, .. }),
            )
            .await?;

            if stood_out && let Some(chat) = SideChat::find(id).await? {
                let nano_id = chat.nano_id;
                feed.publish(Audience::Person(person), FeedEvent::Changed { nano_id });
            }
        }
        ChatId::Group(id) => {
            let stood_out = unread_groups(space_id, person).await?.contains(&id);

            ChatRead::update_or_create(
                ChatRead::user_id.eq(user_id) & ChatRead::group_id.eq(id),
                create!(ChatRead { read_at: now, .. }),
            )
            .await?;

            if stood_out {
                feed.person_changed(person);
            }
        }
        ChatId::Subagent(_) | ChatId::Guest(_) => {}
    }

    Ok(())
}

/// For someone who leaves a space.
pub async fn forget(person: Person, space_id: u64) -> laravel::Result<()> {
    ChatRead::query()
        .filter(ChatRead::user_id.eq(person.id()))
        .filter(db::raw!(
            "(nano_id IN (SELECT id FROM nanos WHERE space_id = {space_id})
                OR side_chat_id IN (
                    SELECT side_chats.id FROM side_chats JOIN nanos ON nanos.id = side_chats.nano_id
                    WHERE nanos.space_id = {space_id}
                )
                OR group_id IN (SELECT id FROM groups WHERE space_id = {space_id}))"
        ))
        .delete()
        .await?;

    Ok(())
}
