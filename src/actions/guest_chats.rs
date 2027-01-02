//! What guests of an artifact and the nano that made it say to each other.
//!
//! Each guest has a conversation of their own there. The nano has nothing in it but that one artifact: not its job,
//! its memory, its computer or anything it's connected to. `ai::guest` says what it's told and can use. A run is
//! for whoever invited the guest, so it costs them and only they can answer what it asks. Just the two of them
//! read what's said.

use std::collections::HashMap;

use laravel::db::{self, values};
use laravel::model::{create, update};
use laravel::time::{Timestamp, ToSpan};
use serde::Serialize;

use crate::actions::delegation::{self, Aftermath};
use crate::actions::devices::Login;
use crate::actions::guests::{self, Visit};
use crate::actions::nanos::PARTICIPANT;
use crate::actions::runs::{self, Ending, Place};
use crate::actions::{spaces, spending, waiting};
use crate::ai::ChosenModel;
use crate::models::{
    GuestMessage, GuestRole, Nano, Page, PageGuest, PageKind, Person, Room, Run, RunStatus, Trigger, User,
};
use crate::services::feed::Feed;
use crate::services::runner::Runner;

/// How often one guest may write in a day at most, whatever someone sets.
pub const MAX_A_DAY: u32 = 500;
/// How many times that all of an artifact's guests together may, or someone could go and join again.
const FOR_ALL: u32 = 10;
/// How many of the latest messages a chat shows.
const SHOWN: u64 = 50;
/// What the ids of these conversations start with, so none is ever left behind. See `sweep`.
const PREFIX: &str = "guest-";

/// Why a guest can't write to the nano now. They hear no more than this, because the rest is between the nano and
/// whoever pays for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WhyNot {
    /// They may only look.
    Role,
    /// Guests can't write here at all.
    Off,
    /// Whoever invited them is gone, and nobody took over.
    Nobody,
    /// They wrote as often as they may today.
    UsedUp,
    /// Its model can't be used for them, or whoever pays holds it back.
    Unavailable,
    /// It still works on what they wrote before.
    Busy,
}

impl WhyNot {
    pub const fn reason(self) -> &'static str {
        match self {
            Self::Role => "You can only look at this.",
            Self::Off => "Guests can’t write here.",
            Self::Nobody => "Nobody here pays for your messages any more. Ask whoever sent you the link.",
            Self::UsedUp => "You wrote as often as you can for now. Try again in a few hours.",
            Self::Unavailable => "You can’t write here right now. Ask whoever sent you the link.",
            Self::Busy => "It’s still working on what you wrote before.",
        }
    }
}

/// How far a message got.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Progress {
    Working,
    /// Whoever pays has to allow something first.
    Waiting,
    Done,
    Failed,
    Stopped,
}

impl From<RunStatus> for Progress {
    fn from(status: RunStatus) -> Self {
        match status {
            RunStatus::Queued | RunStatus::Running | RunStatus::Steered => Self::Working,
            RunStatus::Waiting => Self::Waiting,
            RunStatus::Completed => Self::Done,
            RunStatus::Failed => Self::Failed,
            RunStatus::Stopped => Self::Stopped,
        }
    }
}

/// A message of a guest, and what came of it.
#[derive(Debug, Serialize)]
pub struct Turn {
    id: u64,
    text: String,
    /// Whether the artifact put it together, and they only pressed Send.
    from_artifact: bool,
    answers: Vec<String>,
    progress: Progress,
    /// Why it failed, only for whoever pays. It can say what they spend.
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    at: Timestamp,
}

/// What a guest sees of it.
#[derive(Debug, Serialize)]
pub struct Chat {
    turns: Vec<Turn>,
    /// What the nano is called.
    nano: String,
    /// Who pays for it and reads it too.
    reader: Option<String>,
    /// How often they can still write today.
    left: u32,
    why_not: Option<WhyNot>,
}

/// The id of the conversation a guest has with a nano, if it's still there.
pub async fn conversation_of(nano: &Nano, guest_id: u64) -> laravel::Result<Option<String>> {
    let Some(guest) = PageGuest::find(guest_id).await? else {
        return Ok(None);
    };
    let is_its = Page::find(guest.page_id)
        .await?
        .is_some_and(|page| page.nano_id == nano.id);

    Ok(guest.conversation_id.filter(|_| is_its))
}

/// Everything a guest may see of what they and the nano said, and whether they can write more.
pub async fn load(visit: &Visit) -> laravel::Result<Chat> {
    let Visit { page, guest } = visit;
    let nano = Nano::find_or_fail(page.nano_id).await?;
    let mut turns = turns(guest).await?;

    for turn in &mut turns {
        turn.error = None;
    }

    Ok(Chat {
        turns,
        reader: match guest.invited_by {
            Some(id) => User::find(id).await?.map(|user| user.name),
            None => None,
        },
        left: left(page, guest).await?,
        why_not: why_not(&nano, page, guest).await?,
        nano: nano.name,
    })
}

/// The latest of what a guest wrote to whoever pays now, and what the nano said to it. What they wrote while
/// someone else did isn't anyone's to read.
pub async fn turns(guest: &PageGuest) -> laravel::Result<Vec<Turn>> {
    let (Some(payer), Some(conversation_id)) = (guest.invited_by, guest.conversation_id.as_deref()) else {
        return Ok(Vec::new());
    };
    let mut runs = Run::query()
        .filter(Run::guest_id.eq(guest.id))
        .filter(Run::user_id.eq(payer))
        .order_by(Run::id.desc())
        .limit(SHOWN)
        .get()
        .await?;
    runs.reverse();

    let Some(first) = runs.first().map(|run| run.id) else {
        return Ok(Vec::new());
    };
    let said: Vec<(u64, String)> = db::query!(
        "SELECT json_extract(meta, '$.run_id') AS run_id, content FROM agent_conversation_messages
        WHERE conversation_id = {conversation_id} AND role = 'assistant' AND TRIM(content) != ''
            AND json_extract(meta, '$.run_id') >= {first}
        ORDER BY id"
    )
    .select_as()
    .await?;
    let mut answers: HashMap<u64, Vec<String>> = HashMap::new();

    for (run_id, text) in said {
        answers.entry(run_id).or_default().push(text);
    }

    Ok(runs
        .into_iter()
        .map(|run| Turn {
            answers: answers.remove(&run.id).unwrap_or_default(),
            from_artifact: run.page_id.is_some(),
            progress: run.status.into(),
            id: run.id,
            text: run.prompt,
            error: run.error,
            at: run.created_at,
        })
        .collect())
}

/// Have the nano work on what a guest wrote. `from_artifact` says whether the artifact put it together.
pub async fn send(visit: &Visit, text: &str, from_artifact: bool) -> laravel::Result<Result<(), WhyNot>> {
    let nano = Nano::find_or_fail(visit.page.nano_id).await?;

    let sent = db::transaction(async |_tx| {
        // They may have been removed, or may only look by now, and two of these can come at the same time...
        let mut guest = PageGuest::find(visit.guest.id)
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let page = Page::find(guest.page_id).await?.ok_or_else(|| laravel::abort(404))?;

        if let Some(why) = why_not(&nano, &page, &guest).await? {
            return Ok(Err(why));
        }

        let Some(payer) = payer_of(&nano, &guest).await? else {
            return Ok(Err(WhyNot::Nobody));
        };

        if guest.conversation_id.is_none() {
            let id = open_conversation(&nano).await?;
            update!(guest {
                conversation_id: Some(id)
            })
            .await?;
        }

        GuestMessage::query()
            .filter(GuestMessage::created_at.le(a_day_ago()))
            .delete()
            .await?;
        create!(GuestMessage {
            page_id: page.id,
            guest_id: guest.id,
            created_at: laravel::now(),
        })
        .await?;

        let place = Place {
            guest_id: Some(guest.id),
            ..Place::in_room(Room::MAIN)
        };
        let mut run = runs::add(&nano, payer, Trigger::Guest, text, place).await?;
        // None of these are the words of whoever it's for...
        update!(run {
            outside: true,
            page_id: from_artifact.then_some(page.id),
        })
        .await?;

        Ok(Ok(run))
    })
    .await?;

    let run = match sent {
        Ok(run) => run,
        Err(why) => return Ok(Err(why)),
    };

    changed(&run).await?;
    laravel::resolve::<Runner>().await?.wake_subagents(nano.id).await?;

    Ok(Ok(()))
}

/// End what the nano does for a guest right now.
pub async fn stop(guest: &PageGuest) -> laravel::Result<()> {
    db::transaction(async |_tx| end(vec![guest.id]).await)
        .await?
        .carry_out()
        .await?;

    guests::announce_chat(guest).await
}

/// End everything that's going on for these guests. Call it in a transaction.
pub async fn end(guest_ids: Vec<u64>) -> laravel::Result<Aftermath> {
    let runs = Run::unfinished().filter(Run::guest_id.is_in(guest_ids)).get().await?;

    delegation::end(runs).await
}

/// Nobody reads or goes on with what these guests said before. Call it in the transaction in which whoever pays
/// for them changes.
pub async fn start_over(guest_ids: Vec<u64>) -> laravel::Result<Aftermath> {
    let aftermath = end(guest_ids.clone()).await?;

    PageGuest::query()
        .filter(PageGuest::id.is_in(guest_ids.clone()))
        .update()
        .conversation_id(None::<String>)
        .await?;
    // Those that are still ending go once they have, in `ended`...
    Run::query()
        .filter(Run::guest_id.is_in(guest_ids))
        .filter(Run::status.is_in([RunStatus::Completed, RunStatus::Failed, RunStatus::Stopped]))
        .delete()
        .await?;
    sweep().await?;

    Ok(aftermath)
}

/// Delete every conversation of a guest who's gone, or whom nobody pays for any more. A run that's ending can still
/// save a last message, so this also comes after that.
pub async fn sweep() -> laravel::Result<()> {
    // Everything that starts with it, in a way the index is good for...
    let (from, to) = (PREFIX, "guest.");

    db::query!(
        "DELETE FROM agent_conversation_messages WHERE conversation_id >= {from} AND conversation_id < {to}
            AND conversation_id NOT IN (
                SELECT conversation_id FROM page_guests WHERE conversation_id IS NOT NULL AND invited_by IS NOT NULL
            )"
    )
    .delete()
    .await?;
    db::query!(
        "DELETE FROM agent_conversations WHERE id >= {from} AND id < {to}
            AND id NOT IN (
                SELECT conversation_id FROM page_guests WHERE conversation_id IS NOT NULL AND invited_by IS NOT NULL
            )"
    )
    .delete()
    .await?;

    Ok(())
}

/// The part of ending a guest's run that belongs in a transaction. Nothing else goes by how it went.
pub async fn ended(run: &Run, nano: &Nano, status: RunStatus, ending: &Ending) -> laravel::Result<()> {
    // They may have been removed while it worked, and everything of theirs with them...
    let Some(latest) = Run::find(run.id).await? else {
        return sweep().await;
    };

    waiting::close(nano, &latest).await?;

    let status = if latest.stopping && status != RunStatus::Completed {
        RunStatus::Stopped
    } else {
        status
    };

    Run::query()
        .filter(Run::id.eq(run.id))
        .update()
        .status(status)
        .error(ending.note.clone().filter(|_| status != RunStatus::Stopped))
        .reached_limit(run.reached_limit)
        .await?;

    // It was still working when whoever pays changed, and then nobody may read it...
    let payer = match run.guest_id {
        Some(id) => PageGuest::find(id).await?.and_then(|guest| guest.invited_by),
        None => None,
    };

    if payer != Some(run.user_id) {
        Run::query().filter(Run::id.eq(run.id)).delete().await?;
    }

    sweep().await
}

/// Tell the guest's open page, and that of whoever pays.
pub async fn changed(run: &Run) -> laravel::Result<()> {
    if let Some(id) = run.guest_id
        && let Some(guest) = PageGuest::find(id).await?
    {
        laravel::resolve::<Feed>()
            .await?
            .guest_chat_changed(guest.id, guest.page_id, run.into());
    }

    Ok(())
}

/// Set how often each guest of an artifact may write in a day. None can with 0.
pub async fn limit(page: &Page, login: &Login, a_day: u32) -> laravel::Result<()> {
    login
        .transaction(async || {
            Page::query()
                .filter(Page::id.eq(page.id))
                .update()
                .guest_messages_a_day(a_day.min(MAX_A_DAY))
                .await?;

            Ok(())
        })
        .await?;

    guests::announce(page.id).await
}

/// Pay for a guest whom nobody pays for any more. They start over, because what they wrote before was only for
/// whoever paid then. Returns whether nobody was first.
pub async fn take_over(guest: &PageGuest, login: &Login, by: impl Into<Person>) -> laravel::Result<bool> {
    let by = by.into();
    let taken = login
        .transaction(async || {
            let taken = PageGuest::query()
                .filter(PageGuest::id.eq(guest.id))
                .filter(PageGuest::invited_by.is_null())
                .update()
                .invited_by(Some(by.id()))
                .await?;

            if taken == 0 {
                return Ok(None);
            }

            start_over(vec![guest.id]).await.map(Some)
        })
        .await?;
    let Some(aftermath) = taken else {
        return Ok(false);
    };

    aftermath.carry_out().await?;
    guests::announce(guest.page_id).await?;

    Ok(true)
}

/// Whoever pays for a guest, if they're still in the nano's space.
async fn payer_of(nano: &Nano, guest: &PageGuest) -> laravel::Result<Option<Person>> {
    let Some(user) = (match guest.invited_by {
        Some(id) => User::find(id).await?,
        None => None,
    }) else {
        return Ok(None);
    };
    let payer = Person::from(&user);

    Ok(spaces::role(payer, nano.space_id).await?.is_some().then_some(payer))
}

async fn why_not(nano: &Nano, page: &Page, guest: &PageGuest) -> laravel::Result<Option<WhyNot>> {
    if !guest.role.may_write() {
        return Ok(Some(WhyNot::Role));
    }

    if page.guest_messages_a_day == 0 {
        return Ok(Some(WhyNot::Off));
    }

    let Some(payer) = payer_of(nano, guest).await? else {
        return Ok(Some(WhyNot::Nobody));
    };

    if Run::unfinished().filter(Run::guest_id.eq(guest.id)).exists().await? {
        return Ok(Some(WhyNot::Busy));
    }

    if left(page, guest).await? == 0 {
        return Ok(Some(WhyNot::UsedUp));
    }

    let is_held = Nano::find_or_fail(nano.id).await?.archived_at.is_some()
        || spending::hold_on(nano, payer).await?.is_some()
        || !ChosenModel::may_serve_guests(nano, payer).await?;

    Ok(is_held.then_some(WhyNot::Unavailable))
}

/// How often a guest can still write in these 24 hours.
async fn left(page: &Page, guest: &PageGuest) -> laravel::Result<u32> {
    if !guest.role.may_write() {
        return Ok(0);
    }

    let sent = GuestMessage::query()
        .filter(GuestMessage::page_id.eq(page.id))
        .filter(GuestMessage::created_at.gt(a_day_ago()));
    let own = sent.clone().filter(GuestMessage::guest_id.eq(guest.id)).count().await?;
    let all = sent.count().await?;
    let a_day = page.guest_messages_a_day;
    let left = |most: u32, sent: u64| most.saturating_sub(u32::try_from(sent).unwrap_or(u32::MAX));

    Ok(left(a_day, own).min(left(a_day * FOR_ALL, all)))
}

fn a_day_ago() -> Timestamp {
    laravel::now().timestamp() - 24.hours()
}

async fn open_conversation(nano: &Nano) -> laravel::Result<String> {
    let (id, now) = (format!("{PREFIX}{}", laravel::str::uuid7()), laravel::now());

    db::table("agent_conversations")
        .insert(values! {
            id: id.as_str(),
            participant_type: PARTICIPANT,
            participant_id: nano.id.to_string(),
            title: "Guest",
            created_at: &now,
            updated_at: &now,
        })
        .await?;

    Ok(id)
}

/// Who wrote what waits for an answer, and about what.
#[derive(Clone, Debug, Serialize)]
pub struct Visitor {
    pub id: u64,
    pub name: String,
    pub role: GuestRole,
    pub page_id: u64,
    pub page: String,
    #[serde(skip)]
    pub kind: PageKind,
}

pub async fn visitor(guest_id: Option<u64>) -> laravel::Result<Option<Visitor>> {
    let Some(guest) = (match guest_id {
        Some(id) => PageGuest::find(id).await?,
        None => None,
    }) else {
        return Ok(None);
    };

    Ok(Page::find(guest.page_id).await?.map(|page| Visitor {
        id: guest.id,
        name: guest.name,
        role: guest.role,
        page_id: page.id,
        kind: page.kind,
        page: page.title,
    }))
}
