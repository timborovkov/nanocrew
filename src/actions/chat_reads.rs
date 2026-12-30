//! What someone hasn't read yet of what their nanos wrote.

use std::collections::HashSet;

use laravel::db;
use laravel::model::create;
use laravel::time::Timestamp;

use crate::models::{ChatId, ChatRead, Person};
use crate::services::feed::{Audience, Feed, FeedEvent};

/// The nanos of a space that finished something in their own chat since this person last looked: they said
/// something, or work for this person failed. What they say while they're still at it doesn't count yet, nor does
/// what they do by themselves once a chat is quiet.
pub async fn unread_nanos(space_id: u64, person: impl Into<Person>) -> laravel::Result<HashSet<u64>> {
    let user_id = person.into().id();
    let ids: Vec<(u64,)> = db::query!(
        "SELECT nanos.id FROM nanos
        JOIN space_members ON space_members.space_id = nanos.space_id AND space_members.user_id = {user_id}
        LEFT JOIN chat_reads ON chat_reads.nano_id = nanos.id AND chat_reads.user_id = {user_id}
        WHERE nanos.space_id = {space_id} AND nanos.archived_at IS NULL AND MAX(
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
            ), ''),
            COALESCE((
                SELECT CASE runs.status WHEN 'failed' THEN runs.updated_at END FROM runs
                WHERE runs.nano_id = nanos.id AND runs.user_id = {user_id}
                    AND runs.group_id IS NULL AND runs.subagent_id IS NULL
                    AND runs.trigger NOT IN ('learning', 'work_report')
                ORDER BY runs.id DESC LIMIT 1
            ), '')
        ) > COALESCE(chat_reads.read_at, space_members.created_at)"
    )
    .select_as()
    .await?;

    Ok(ids.into_iter().map(|(id,)| id).collect())
}

/// The groups of a space where a nano wrote something since this person last looked.
pub async fn unread_groups(space_id: u64, person: impl Into<Person>) -> laravel::Result<HashSet<u64>> {
    let user_id = person.into().id();
    let ids: Vec<(u64,)> = db::query!(
        "SELECT groups.id FROM groups
        JOIN space_members ON space_members.space_id = groups.space_id AND space_members.user_id = {user_id}
        LEFT JOIN chat_reads ON chat_reads.group_id = groups.id AND chat_reads.user_id = {user_id}
        WHERE groups.space_id = {space_id} AND (
            SELECT messages.created_at FROM group_messages AS messages
            WHERE messages.group_id = groups.id AND messages.author IS NOT NULL
            ORDER BY messages.id DESC LIMIT 1
        ) > COALESCE(chat_reads.read_at, space_members.created_at)"
    )
    .select_as()
    .await?;

    Ok(ids.into_iter().map(|(id,)| id).collect())
}

/// This person has a chat in front of them. If there was something new, their other pages hear that it's read.
pub async fn read(chat: ChatId, space_id: u64, person: impl Into<Person>) -> laravel::Result<()> {
    let person = person.into();
    let user_id = person.id();
    let now = Timestamp::from(laravel::now());
    let feed = laravel::resolve::<Feed>().await?;

    match chat {
        ChatId::Nano(id) if unread_nanos(space_id, person).await?.contains(&id) => {
            ChatRead::update_or_create(
                ChatRead::user_id.eq(user_id) & ChatRead::nano_id.eq(id),
                create!(ChatRead { read_at: now, .. }),
            )
            .await?;
            feed.publish(Audience::Person(person), FeedEvent::Changed { nano_id: id });
        }
        ChatId::Group(id) if unread_groups(space_id, person).await?.contains(&id) => {
            ChatRead::update_or_create(
                ChatRead::user_id.eq(user_id) & ChatRead::group_id.eq(id),
                create!(ChatRead { read_at: now, .. }),
            )
            .await?;
            feed.person_changed(person);
        }
        _ => {}
    }

    Ok(())
}

/// For someone who leaves a space.
pub async fn forget(person: Person, space_id: u64) -> laravel::Result<()> {
    ChatRead::query()
        .filter(ChatRead::user_id.eq(person.id()))
        .filter(db::raw!(
            "(nano_id IN (SELECT id FROM nanos WHERE space_id = {space_id})
                OR group_id IN (SELECT id FROM groups WHERE space_id = {space_id}))"
        ))
        .delete()
        .await?;

    Ok(())
}
