//! Messages that wait until a chat is done with what's going on, and then get a turn of their own.
//!
//! Each is a row until then, and only `take` turns one into a run. So it's one transaction that decides
//! whether a message was changed, deleted or sent, however many devices or nanos are at it.

use std::collections::HashSet;

use laravel::db::{self, Json};
use laravel::http::UploadedFile;
use laravel::model::create;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::actions::devices::Login;
use crate::actions::groups::{Asked, Refusal};
use crate::actions::replies::{self, Quote, Within};
use crate::actions::runs::Work;
use crate::actions::{delegation, groups, routine_runs, runs, side_chats, spaces, uploads};
use crate::models::{
    ChatId, Group, GroupMessage, Nano, Pause, Person, Question, QueuedMessage, Reply, Room, Run, RunStatus, SideChat,
    Trigger,
};
use crate::services::feed::Feed;

/// How many messages one person can queue in a chat.
const MAX_QUEUED: usize = 20;

/// What someone has queued in one chat, for their page.
#[derive(Serialize)]
pub struct Queue {
    /// Whether something is going on that a message would wait for.
    is_busy: bool,
    /// The nano that needs their answer, if everything here waits for that.
    asker: Option<String>,
    paused: Option<Pause>,
    /// Why the message whose turn it was couldn't go.
    problem: Option<String>,
    messages: Vec<Waiting>,
}

#[derive(Serialize)]
struct Waiting {
    id: u64,
    text: String,
    files: Vec<File>,
    replies: Vec<Quote>,
}

#[derive(Serialize)]
struct File {
    name: String,
    size: u64,
}

/// What a message says and comes with.
#[derive(Default)]
pub struct Words<'a> {
    pub text: &'a str,
    pub files: &'a [UploadedFile],
    pub mentions: &'a [u64],
    pub replies: &'a [Reply],
    /// When they wrote it, if it waited before it was sent.
    pub written_at: Option<Timestamp>,
}

/// Who has a new run.
type Sent = Vec<Nano>;

pub async fn load(chat: ChatId, viewer: impl Into<Person>) -> laravel::Result<Queue> {
    let viewer = viewer.into();
    let queued = of(chat, viewer).await?;
    let keys = || {
        let replies = queued.iter().flat_map(|message| message.replies.iter());

        replies.map(|reply| reply.key.as_str())
    };
    let quotes = match chat {
        _ if keys().next().is_none() => Default::default(),
        ChatId::Nano(_) | ChatId::Side(_) => match side_chats::nano_in(chat).await? {
            Some(nano) => replies::quotes(Within::Nano(&nano), viewer, keys()).await?,
            None => Default::default(),
        },
        ChatId::Group(id) => replies::quotes(Within::Group(id), viewer, keys()).await?,
        ChatId::Subagent(_) | ChatId::Guest(_) => Default::default(),
    };

    let hold = hold(chat, viewer).await?;

    Ok(Queue {
        is_busy: hold != Hold::Nothing,
        asker: match hold {
            Hold::Answer(nano_id) => Some(Nano::find_or_fail(nano_id).await?.name),
            _ => None,
        },
        paused: queued.first().and_then(|message| message.paused),
        problem: queued.iter().find_map(|message| message.problem.clone()),
        messages: queued
            .into_iter()
            .map(|message| Waiting {
                id: message.id,
                text: message.text,
                files: message
                    .files
                    .0
                    .into_iter()
                    .map(|file| File {
                        name: file.name,
                        size: file.size,
                    })
                    .collect(),
                replies: replies::shown(&message.replies, &quotes),
            })
            .collect(),
    })
}

/// Queue a message. It goes right away if there's nothing to wait for by now.
pub async fn add(
    chat: ChatId,
    person: impl Into<Person>,
    login: &Login,
    words: &Words<'_>,
) -> laravel::Result<Result<(), Refusal>> {
    let person = person.into();
    let kept = match chat {
        ChatId::Nano(_) | ChatId::Side(_) => {
            let nano = side_chats::nano_in(chat).await?.ok_or_else(|| laravel::abort(404))?;

            uploads::keep(nano.id, words.files).await?
        }
        ChatId::Group(_) | ChatId::Subagent(_) | ChatId::Guest(_) => Vec::new(),
    };
    let added = login
        .transaction(async || {
            let (space_id, is_archived) = match chat {
                ChatId::Nano(_) | ChatId::Side(_) => {
                    let nano = side_chats::nano_in(chat).await?.ok_or_else(|| laravel::abort(404))?;
                    (nano.space_id, nano.archived_at.is_some())
                }
                ChatId::Group(id) => (Group::find_or_fail(id).await?.space_id, false),
                // The one is part of a chat, and the other takes one message at a time...
                ChatId::Subagent(_) | ChatId::Guest(_) => return Err(laravel::abort(404)),
            };

            if is_archived {
                return Err(laravel::abort_with(409, "This nano is archived. Restore it first."));
            }

            laravel::abort_unless(spaces::role(person, space_id).await?.is_some(), 404)?;

            let queued = of(chat, person).await?;

            if queued.len() >= MAX_QUEUED {
                return Ok(Err(format!(
                    "You can queue up to {MAX_QUEUED} messages here. Send or delete one first."
                )));
            }

            let (nano_id, side_chat_id, group_id) = match chat {
                ChatId::Nano(id) => (Some(id), None, None),
                ChatId::Side(id) => (None, Some(id), None),
                ChatId::Group(id) => (None, None, Some(id)),
                ChatId::Subagent(_) | ChatId::Guest(_) => (None, None, None),
            };
            // Settled now, because a nano may ask something else before this goes...
            let asked = match chat {
                ChatId::Group(id) => groups::asking(&Group::find_or_fail(id).await?, person).await?,
                _ => None,
            };
            let (question_id, open_question_id) = match asked {
                Some(Asked::InWords(message)) => (Some(message.id), None),
                Some(Asked::WithOptions(question)) => (None, Some(question.id)),
                None => (None, None),
            };
            let last = queued.last();

            create!(QueuedMessage {
                nano_id: nano_id,
                side_chat_id: side_chat_id,
                group_id: group_id,
                user_id: person.id(),
                text: words.text,
                files: kept.clone(),
                mentions: words.mentions.to_vec(),
                replies: words.replies.to_vec(),
                question_id: question_id,
                open_question_id: open_question_id,
                position: last.map_or(0, |message| message.position + 1),
                paused: last.and_then(|message| message.paused),
            })
            .await?;

            Ok(Ok(()))
        })
        .await;

    if !matches!(added, Ok(Ok(()))) {
        uploads::discard(&kept).await;
    }

    if let Err(refusal) = added? {
        return Ok(Err(refusal));
    }

    advance(chat).await?;
    tell(chat).await?;

    Ok(Ok(()))
}

/// Change what a message says. Its files stay.
pub async fn change(message: &QueuedMessage, login: &Login, text: &str) -> laravel::Result<()> {
    let changed = login
        .transaction(async || {
            // What it says may have changed since it was looked up...
            let Some(now) = QueuedMessage::find(message.id).await? else {
                return Ok(0);
            };

            QueuedMessage::query()
                .filter(QueuedMessage::id.eq(message.id))
                .update()
                .text(text)
                .replies(Json(replies::moved(&now.replies, &now.text, text)))
                .problem(None::<String>)
                .await
        })
        .await?;

    still_there(message, changed).await
}

pub async fn delete(message: &QueuedMessage) -> laravel::Result<()> {
    let deleted = QueuedMessage::query()
        .filter(QueuedMessage::id.eq(message.id))
        .delete()
        .await?;

    still_there(message, deleted).await?;
    uploads::discard(&message.files.0).await;

    Ok(())
}

/// Its turn may have come since it was looked up. Then it's a message like any other, and too late.
async fn still_there(message: &QueuedMessage, found: u64) -> laravel::Result<()> {
    laravel::abort_unless(found > 0, 404)?;

    if let Some(chat) = message.chat() {
        tell(chat).await?;
    }

    Ok(())
}

/// Put a message behind another one, or first. One that has gone meanwhile was before all others.
pub async fn place(message: &QueuedMessage, after: Option<u64>) -> laravel::Result<()> {
    let Some(chat) = message.chat() else { return Ok(()) };

    db::transaction(async |_tx| {
        let mut ids: Vec<u64> = of(chat, message.into()).await?.iter().map(|other| other.id).collect();
        let count = ids.len();
        ids.retain(|id| *id != message.id);
        laravel::abort_unless(ids.len() < count, 404)?;

        let at = ids
            .iter()
            .position(|id| Some(*id) == after)
            .map_or(0, |before| before + 1);
        ids.insert(at, message.id);

        for (position, id) in (0_u32..).zip(ids) {
            QueuedMessage::query()
                .filter(QueuedMessage::id.eq(id))
                .update()
                .position(position)
                .await?;
        }

        Ok(())
    })
    .await?;

    tell(chat).await
}

/// Send a message without waiting any longer, also when the others are paused.
pub async fn send(message: &QueuedMessage, login: &Login) -> laravel::Result<Result<(), Refusal>> {
    let sent = login
        .transaction(async || {
            let message = QueuedMessage::query()
                .filter(QueuedMessage::id.eq(message.id))
                .first_or_fail()
                .await?;

            take(&message).await
        })
        .await?;

    match sent {
        Ok(nanos) => {
            wake(&nanos).await?;

            if let Some(chat) = message.chat() {
                tell(chat).await?;
            }

            Ok(Ok(()))
        }
        Err(refusal) => Ok(Err(refusal)),
    }
}

/// Let what this person queued go on after a pause.
pub async fn resume(chat: ChatId, person: impl Into<Person>, login: &Login) -> laravel::Result<()> {
    let person = person.into();
    login
        .transaction(async || set_pause(chat, Some(person), None).await)
        .await?;
    advance(chat).await?;

    tell(chat).await
}

/// Keep what this person queued from going by itself, or what everyone did. Call it in the transaction
/// that ends the work.
pub async fn pause(chat: ChatId, person: Option<Person>, why: Pause) -> laravel::Result<()> {
    set_pause(chat, person, Some(why)).await
}

/// Pause what waits behind a run that didn't end well, because it may build on that. What a nano does
/// for another or by itself, and how one of its subagents ends, is no such thing. Call it in the transaction that ends the run.
pub async fn ended(run: &Run, status: RunStatus) -> laravel::Result<()> {
    let why = match status {
        RunStatus::Stopped => Pause::Stopped,
        RunStatus::Completed if !run.reached_limit => return Ok(()),
        _ => Pause::Failed,
    };

    // It wasn't what they asked for...
    if run.trigger.looks_back() {
        return Ok(());
    }

    // A nano that another one named in a group works on the same message as the rest of them...
    let is_for_nano = match run.exchange_id {
        Some(id) => delegation::brought(id)
            .await?
            .is_none_or(|brought| brought.trigger != Trigger::Mention),
        None => false,
    };

    if is_for_nano || !run.is_nanos_own() || routine_runs::is_behind(run).await? {
        return Ok(());
    }

    pause(run.chat(), Some(run.into()), why).await
}

/// Forget what this person queued with these nanos and in this space's groups, because they left. Call it
/// in the transaction that takes them out. `sweep` removes the files.
pub async fn forget(person: Person, space_id: u64) -> laravel::Result<()> {
    let nanos = Nano::query()
        .filter(Nano::space_id.eq(space_id))
        .pluck(Nano::id)
        .await?;
    let side_chats = SideChat::query()
        .filter(SideChat::nano_id.is_in(nanos.clone()))
        .pluck(SideChat::id)
        .await?;
    let groups = Group::query()
        .filter(Group::space_id.eq(space_id))
        .pluck(Group::id)
        .await?;

    QueuedMessage::query()
        .filter(QueuedMessage::user_id.eq(person.id()))
        .filter(
            QueuedMessage::nano_id.is_in(nanos)
                | QueuedMessage::side_chat_id.is_in(side_chats)
                | QueuedMessage::group_id.is_in(groups),
        )
        .delete()
        .await?;

    Ok(())
}

/// Send what can go in each chat this nano is in, because it may just have finished something. A problem
/// with one queue is only reported, so it never keeps a nano from its other work.
pub async fn go_on(nano_id: u64) {
    if let Err(error) = go_on_everywhere(nano_id).await {
        laravel::report(error);
    }
}

async fn go_on_everywhere(nano_id: u64) -> laravel::Result<()> {
    advance(ChatId::Nano(nano_id)).await?;

    for id in side_chats::of(nano_id).await? {
        advance(ChatId::Side(id)).await?;
    }

    for group_id in groups::with(nano_id).await? {
        advance(ChatId::Group(group_id)).await?;
    }

    Ok(())
}

/// Pick up every queue after a restart.
pub async fn recover() -> laravel::Result<()> {
    let waiting = QueuedMessage::query()
        .filter(QueuedMessage::paused.is_null())
        .get()
        .await?;
    let chats: HashSet<ChatId> = waiting.iter().filter_map(QueuedMessage::chat).collect();

    for chat in chats {
        // One that fails is no reason to hold up the others...
        if let Err(error) = advance(chat).await {
            laravel::report(error);
        }
    }

    Ok(())
}

/// Send the next message in a chat, if nothing is left to wait for.
pub async fn advance(chat: ChatId) -> laravel::Result<()> {
    if in_chat(chat).await?.iter().all(|message| message.paused.is_some()) {
        return Ok(());
    }

    loop {
        let mut head = None;
        let sent = db::transaction(async |_tx| {
            head = next(chat).await?;

            match &head {
                Some(next) => take(next).await,
                None => Ok(Ok(Vec::new())),
            }
        })
        .await;
        let Some(head) = head else {
            return sent.map(|_| ());
        };

        let problem = match sent {
            Ok(Ok(nanos)) => {
                wake(&nanos).await?;

                return tell(chat).await;
            }
            // The chat can't take it, such as when everyone it's for is archived...
            Ok(Err(refusal)) => refusal,
            Err(error) => {
                laravel::report(error);

                "A message couldn't be sent. Resume to try again.".to_owned()
            }
        };

        // It would go the same way each time, but someone else's may be fine...
        hold_back(chat, &head, &problem).await?;
        tell(chat).await?;
    }
}

/// Pause what someone queued, because its first message can't go.
async fn hold_back(chat: ChatId, message: &QueuedMessage, problem: &str) -> laravel::Result<()> {
    db::transaction(async |_tx| {
        pause(chat, Some(message.into()), Pause::Failed).await?;

        QueuedMessage::query()
            .filter(QueuedMessage::id.eq(message.id))
            .update()
            .problem(Some(problem.to_owned()))
            .await?;

        Ok(())
    })
    .await
}

/// The first message of whoever has waited longest, among those with nothing going on here.
async fn next(chat: ChatId) -> laravel::Result<Option<QueuedMessage>> {
    let mut waiting = in_chat(chat).await?;
    waiting.retain(|message| message.paused.is_none());

    let mut heads: Vec<QueuedMessage> = Vec::new();

    // In the order they go for each person, so the first one is that person's next...
    for message in waiting {
        if !heads.iter().any(|head| head.user_id == message.user_id) {
            heads.push(message);
        }
    }

    heads.sort_by_key(|head| (head.created_at, head.id));

    for head in heads {
        if hold(chat, (&head).into()).await? == Hold::Nothing {
            return Ok(Some(head));
        }
    }

    Ok(None)
}

/// Turn a message into a run, or into one for each nano that a group's message is for. Call it in a
/// transaction, and `wake` those nanos after it.
async fn take(message: &QueuedMessage) -> laravel::Result<Result<Sent, Refusal>> {
    let person = Person::from(message);
    let sent = match message.chat() {
        Some(chat @ (ChatId::Nano(_) | ChatId::Side(_))) => {
            let (Some(nano), Some(room)) = (side_chats::nano_in(chat).await?, Room::of(chat)) else {
                return Ok(Ok(Vec::new()));
            };

            if nano.archived_at.is_some() {
                return Ok(Err("This nano is archived. Restore it first.".to_owned()));
            }

            let work = Work {
                replies: &message.replies,
                // Some of what it answers may be gone by now, and what they say still counts...
                seen: replies::sight_of(&nano, person, &message.replies).await?,
                written_at: Some(message.created_at),
                ..Work::new(room, person, Trigger::Message, &message.text)
            };

            runs::save(&nano, &work, &message.files.0).await?;

            vec![nano]
        }
        Some(ChatId::Group(id)) => {
            let group = Group::find_or_fail(id).await?;

            let asked = match (message.question_id, message.open_question_id) {
                (Some(id), _) => GroupMessage::find(id).await?.map(Asked::InWords),
                (None, Some(id)) => Question::find(id).await?.map(Asked::WithOptions),
                (None, None) => None,
            };
            let asked_by = asked.and_then(|asked| asked.nano_id());

            let words = Words {
                text: &message.text,
                mentions: &message.mentions,
                replies: &message.replies,
                written_at: Some(message.created_at),
                ..Words::default()
            };

            match groups::say(&group, person, &words, asked_by).await? {
                Ok(nanos) => nanos,
                Err(refusal) => return Ok(Err(refusal)),
            }
        }
        Some(ChatId::Subagent(_) | ChatId::Guest(_)) | None => Vec::new(),
    };

    QueuedMessage::query()
        .filter(QueuedMessage::id.eq(message.id))
        .delete()
        .await?;

    Ok(Ok(sent))
}

async fn wake(nanos: &[Nano]) -> laravel::Result<()> {
    for nano in nanos {
        runs::start(nano).await?;
    }

    Ok(())
}

/// What a message has to wait for.
#[derive(PartialEq, Eq)]
enum Hold {
    Nothing,
    Work,
    /// Only the person's own answer to this nano.
    Answer(u64),
}

/// What's going on in a chat that this person's next message has to wait for: the nanos' own work for
/// anyone, and what waits for this person or for another nano's answer to them. That includes what a
/// routine asks them here. What waits for someone else may take days, and subagents work beside the chat.
async fn hold(chat: ChatId, person: Person) -> laravel::Result<Hold> {
    let (unfinished, nano_ids, room) = match chat {
        ChatId::Nano(_) | ChatId::Side(_) => {
            let (Some(nano), Some(room)) = (side_chats::nano_in(chat).await?, Room::of(chat)) else {
                return Ok(Hold::Nothing);
            };
            let mut unfinished = runs::unfinished(vec![nano.id]).await?;
            // It stops looking back once there's something to do...
            unfinished.retain(|run| run.conversation() == chat && !run.trigger.looks_back());

            (unfinished, vec![nano.id], room)
        }
        ChatId::Group(id) => {
            let group = Group::find_or_fail(id).await?;
            let nano_ids = groups::members(&group)
                .await?
                .into_iter()
                .map(|(_, nano)| nano.id)
                .collect();

            let mut unfinished = groups::unfinished(&group).await?;
            unfinished.retain(|run| run.conversation() == chat);

            (unfinished, nano_ids, Room::group(id))
        }
        ChatId::Subagent(_) | ChatId::Guest(_) => return Ok(Hold::Nothing),
    };

    if unfinished.iter().any(|run| run.status != RunStatus::Waiting) {
        return Ok(Hold::Work);
    }

    if let Some(run) = unfinished.iter().find(|run| Person::from(*run) == person) {
        return Ok(Hold::Answer(run.nano_id));
    }

    let asked = delegation::open_among(nano_ids, room).await?;
    let waits = asked.iter().any(|exchange| Person::from(exchange) == person);

    Ok(if waits { Hold::Work } else { Hold::Nothing })
}

/// Whether this person has anything queued in a chat.
pub async fn has_any(chat: ChatId, person: Person) -> laravel::Result<bool> {
    Ok(!of(chat, person).await?.is_empty())
}

/// Whether something this person queued in a chat goes as soon as it can.
pub async fn has_next(chat: ChatId, person: Person) -> laravel::Result<bool> {
    Ok(of(chat, person).await?.iter().any(|message| message.paused.is_none()))
}

/// Whether what this person queued has an answer to a question in a group.
pub async fn has_answer(person: Person, asked: &Asked) -> laravel::Result<bool> {
    let answers = match asked {
        Asked::InWords(message) => QueuedMessage::question_id.eq(message.id),
        Asked::WithOptions(question) => QueuedMessage::open_question_id.eq(question.id),
    };

    QueuedMessage::query()
        .filter(QueuedMessage::user_id.eq(person.id()))
        .filter(answers)
        .exists()
        .await
}

/// Everything queued in a chat, each person's in the order it goes.
async fn in_chat(chat: ChatId) -> laravel::Result<Vec<QueuedMessage>> {
    let messages = QueuedMessage::query()
        .order_by(QueuedMessage::position.asc())
        .order_by(QueuedMessage::id.asc());

    match chat {
        ChatId::Nano(id) => messages.filter(QueuedMessage::nano_id.eq(id)).get().await,
        ChatId::Side(id) => messages.filter(QueuedMessage::side_chat_id.eq(id)).get().await,
        ChatId::Group(id) => messages.filter(QueuedMessage::group_id.eq(id)).get().await,
        ChatId::Subagent(_) | ChatId::Guest(_) => Ok(Vec::new()),
    }
}

async fn of(chat: ChatId, person: Person) -> laravel::Result<Vec<QueuedMessage>> {
    let mut messages = in_chat(chat).await?;
    messages.retain(|message| Person::from(message) == person);

    Ok(messages)
}

async fn set_pause(chat: ChatId, person: Option<Person>, paused: Option<Pause>) -> laravel::Result<()> {
    let ids: Vec<u64> = in_chat(chat)
        .await?
        .iter()
        .filter(|message| person.is_none_or(|person| Person::from(*message) == person))
        .map(|message| message.id)
        .collect();

    QueuedMessage::query()
        .filter(QueuedMessage::id.is_in(ids))
        .update()
        .paused(paused)
        .problem(None::<String>)
        .await?;

    Ok(())
}

/// Every open page of the chat reads it again.
async fn tell(chat: ChatId) -> laravel::Result<()> {
    let feed = laravel::resolve::<Feed>().await?;

    match chat {
        ChatId::Nano(_) | ChatId::Side(_) => {
            if let Some(nano) = side_chats::nano_in(chat).await? {
                feed.changed(&nano);
            }
        }
        ChatId::Group(id) => {
            if let Some(group) = Group::find(id).await? {
                feed.space_changed(group.space_id);
            }
        }
        ChatId::Subagent(_) | ChatId::Guest(_) => {}
    }

    Ok(())
}

/// Where the files of queued messages are, for `uploads`.
pub async fn files_of(nano_id: Option<u64>) -> laravel::Result<Vec<uploads::Kept>> {
    let messages = QueuedMessage::query();
    let messages = match nano_id {
        Some(id) => messages
            .filter(QueuedMessage::nano_id.eq(id) | QueuedMessage::side_chat_id.is_in(side_chats::of(id).await?)),
        None => messages,
    };

    Ok(messages
        .get()
        .await?
        .into_iter()
        .flat_map(|message| message.files.0)
        .collect())
}
