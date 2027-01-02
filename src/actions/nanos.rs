use std::collections::BTreeSet;

use laravel::db::{self, values};
use laravel::model::{create, update};
use laravel::prelude::Inject;
use laravel::time::Timestamp;

use crate::actions::delegation::Aftermath;
use crate::actions::pictures::Redrawn;
use crate::actions::{
    audit, delegation, groups, guest_chats, guests, message_queue, pull_requests, routine_runs, routines, runs,
    steering, subagents, tasks, uploads, waiting,
};
use crate::models::{ChatId, Computer, Memory, Nano, NanoPicture, Pause, Person, Run, RunStatus, UsageRecord, User};
use crate::services::feed::Feed;
use crate::services::sandbox::Sandbox;

/// The participant type stored conversations are filed under.
pub const PARTICIPANT: &str = "nanos";

/// How a nano introduces itself, and what it's for.
#[derive(Default)]
pub struct Profile {
    pub name: String,
    pub role: String,
    pub job: String,
    pub color: String,
    pub glyph: u32,
    pub picture: Option<String>,
}

/// The parts of a profile to change. `None` leaves a part alone.
#[derive(Default)]
pub struct Edit {
    pub name: Option<String>,
    pub role: Option<String>,
    pub job: Option<String>,
    pub introduction: Option<String>,
    pub color: Option<String>,
    pub glyph: Option<u32>,
    /// One of `PICTURES`, or none, which lets go of one they gave it.
    pub picture: Option<Option<String>>,
    /// Whether it can manage other nanos.
    pub manages: Option<bool>,
    /// What the text being changed said when the owner started on it.
    pub seen: String,
}

impl Edit {
    /// Whether anything is about the nano itself, and not about how it works for one person.
    pub fn changes_anything(&self) -> bool {
        self.name.is_some()
            || self.role.is_some()
            || self.job.is_some()
            || self.introduction.is_some()
            || self.color.is_some()
            || self.glyph.is_some()
            || self.picture.is_some()
            || self.manages.is_some()
    }
}

/// A face for each of several new nanos, so they're easy to tell apart.
pub fn look(index: usize) -> (&'static str, u32) {
    const COLORS: [&str; 6] = ["#4a5fd0", "#0d7a64", "#c2356b", "#c98a1b", "#8b5cf6", "#74a83f"];

    (COLORS[index % COLORS.len()], index as u32 + 1)
}

/// Hire a nano into a space. The caller makes sure it's one of theirs.
pub async fn hire(user: &User, space_id: u64, profile: Profile) -> laravel::Result<Nano> {
    hire_into(user, space_id, profile, &laravel::str::uuid7().to_string()).await
}

/// The same, with the ID of its conversation. No two nanos can have the same one.
pub async fn hire_into(user: &User, space_id: u64, profile: Profile, conversation_id: &str) -> laravel::Result<Nano> {
    let sandbox = new_sandbox();

    db::transaction(async |_tx| {
        let nano = create!(Nano {
            space_id: space_id,
            creator: user,
            name_by: Some(user.id),
            role_by: Some(user.id),
            job_by: Some(user.id),
            name: &profile.name,
            role: &profile.role,
            job: &profile.job,
            color: &profile.color,
            glyph: profile.glyph,
            picture: profile.picture.clone(),
            conversation_id: conversation_id,
            sandbox: &sandbox,
        })
        .await?;

        open_conversation(&nano).await?;

        Ok(nano)
    })
    .await
}

/// A name for a nano's container and volume. `backups` only takes names like this.
pub fn new_sandbox() -> String {
    format!("nanocrew-{}", laravel::str::uuid7())
}

pub async fn open_conversation(nano: &Nano) -> laravel::Result<()> {
    let now = laravel::now();

    db::table("agent_conversations")
        .insert(values! {
            id: nano.conversation_id.as_str(),
            participant_type: PARTICIPANT,
            participant_id: nano.id.to_string(),
            title: nano.name.as_str(),
            created_at: &now,
            updated_at: &now,
        })
        .await?;

    Ok(())
}

/// Change parts of a profile.
///
/// Returns false, and changes nothing, if a text has moved on from what the owner saw.
pub async fn edit(nano: &Nano, person: impl Into<Person>, edit: &Edit) -> laravel::Result<bool> {
    let person = person.into();

    db::transaction(async |_tx| {
        let nano = Nano::find_or_fail(nano.id).await?;

        let stale = [
            (&edit.name, &nano.name),
            (&edit.role, &nano.role),
            (&edit.job, &nano.job),
            (&edit.introduction, &nano.introduction),
        ]
        .into_iter()
        .any(|(new, now)| {
            new.as_ref()
                .is_some_and(|new| new != now && edit.seen.trim() != now.trim())
        });

        if stale {
            return Ok(false);
        }

        write(&nano, person, edit).await?;

        Ok(true)
    })
    .await
}

/// Someone read all that a nano wrote about this one, and it's right. That only counts for the text they
/// saw, so it returns false if it says something else by now.
pub async fn vouch(nano: &Nano, person: impl Into<Person>, seen: &str) -> laravel::Result<bool> {
    let person = person.into();

    db::transaction(async |_tx| {
        let mut nano = Nano::find_or_fail(nano.id).await?;

        if nano.written_by_nano.is_none() {
            return Ok(true);
        }

        if nano.text_version() != seen {
            return Ok(false);
        }

        // Words that a nano wrote for one person aren't theirs just because someone else likes them...
        update!(nano {
            name_by: Some(person.id()),
            role_by: Some(person.id()),
            job_by: Some(person.id()),
            introduction_by: Some(person.id()),
            written_by_nano: None::<String>,
        })
        .await?;

        Ok(true)
    })
    .await
}

/// Save the parts of a profile that change, whatever was there. Do it in a transaction that looked.
pub async fn write(nano: &Nano, person: Person, edit: &Edit) -> laravel::Result<Nano> {
    let mut nano = Nano::find_or_fail(nano.id).await?;
    let (name, role, job) = (nano.name.clone(), nano.role.clone(), nano.job.clone());
    let introduction = nano.introduction.clone();
    let (color, glyph) = (nano.color.clone(), nano.glyph);
    let picture = nano.picture.clone();
    let manages = nano.manages;
    let by = |new: &Option<String>, now: &str, by: Option<u64>| match new {
        Some(new) if new != now => Some(person.id()),
        _ => by,
    };
    let (name_by, role_by, job_by, introduction_by) = (
        by(&edit.name, &name, nano.name_by),
        by(&edit.role, &role, nano.role_by),
        by(&edit.job, &job, nano.job_by),
        by(&edit.introduction, &introduction, nano.introduction_by),
    );

    update!(nano {
        name: edit.name.clone().unwrap_or(name),
        role: edit.role.clone().unwrap_or(role),
        job: edit.job.clone().unwrap_or(job),
        introduction: edit.introduction.clone().unwrap_or(introduction),
        name_by: name_by,
        role_by: role_by,
        job_by: job_by,
        introduction_by: introduction_by,
        color: edit.color.clone().unwrap_or(color),
        glyph: edit.glyph.unwrap_or(glyph),
        picture: edit.picture.clone().unwrap_or(picture),
        manages: edit.manages.unwrap_or(manages),
    })
    .await?;

    if edit.picture.is_some() {
        forget_picture(&nano).await?;
    }

    Ok(nano)
}

/// Give a nano a picture of someone's own, in place of the one it had.
pub async fn set_picture(nano: &Nano, picture: Redrawn) -> laravel::Result<()> {
    // Never the same one twice, so a browser can keep what it has...
    let key = laravel::str::uuid7().to_string();

    db::transaction(async |_tx| {
        forget_picture(nano).await?;

        create!(NanoPicture {
            nano_id: nano.id,
            key: &key,
            media_type: picture.media_type,
            image: picture.bytes,
        })
        .await?;

        update!(Nano::query().filter(Nano::id.eq(nano.id)) { picture: Some(key) }).await?;

        Ok(())
    })
    .await
}

async fn forget_picture(nano: &Nano) -> laravel::Result<()> {
    NanoPicture::query()
        .filter(NanoPicture::nano_id.eq(nano.id))
        .delete()
        .await?;

    Ok(())
}

/// Set a nano aside. What it had left to do is dropped, and everything it has stays. Messages it
/// hasn't read stay in the chat, as they do after a stop.
///
/// The caller holds `Runner::reserve`, so nothing is running.
pub async fn archive(nano: &Nano, sandbox: &Sandbox) -> laravel::Result<()> {
    let aftermath = record_archive(nano).await?;

    end_archived(nano, sandbox, aftermath).await
}

/// The part of `archive` that belongs in a transaction. Give what it returns to `end_archived` after.
pub async fn record_archive(nano: &Nano) -> laravel::Result<Aftermath> {
    db::transaction(async |_tx| {
        // Nobody will answer these now, and they never ran...
        waiting::close_all(nano).await?;

        subagents::close_all(nano).await?;

        update!(Nano::query().filter(Nano::id.eq(nano.id)) {
            archived_at: laravel::now(),
        })
        .await?;

        for run in runs::unfinished(vec![nano.id]).await? {
            routine_runs::forget_webhook(&run).await?;
        }

        update!(Run::query()
            .filter(Run::nano_id.eq(nano.id))
            .filter(Run::status.is_in([RunStatus::Queued, RunStatus::Running, RunStatus::Waiting])) {
            status: RunStatus::Stopped,
        })
        .await?;

        routines::set_aside(nano).await?;
        steering::let_go(nano).await?;
        message_queue::pause(ChatId::Nano(nano.id), None, Pause::Stopped).await?;
        runs::on_heap(|| delegation::leave(nano, "archived")).await
    })
    .await
}

pub async fn end_archived(nano: &Nano, sandbox: &Sandbox, aftermath: Aftermath) -> laravel::Result<()> {
    aftermath.carry_out().await?;
    // Its groups may have waited only for this one...
    message_queue::go_on(nano.id).await;

    // Commands can leave programs running in the background. Its files stay...
    if let Err(error) = sandbox.interrupt(&nano.sandbox).await {
        tracing::warn!(sandbox = nano.sandbox, %error, "couldn't stop an archived nano's container");
    }

    Ok(())
}

pub async fn restore(nano: &mut Nano) -> laravel::Result<()> {
    db::transaction(async |_tx| {
        update!(nano {
            archived_at: None::<Timestamp>
        })
        .await?;

        pull_requests::take_up(nano).await?;
        routines::take_up(nano).await
    })
    .await
}

/// Delete a nano. `keep_memory` leaves what it remembered to the rest of the crew.
pub async fn retire(nano: Nano, sandbox: &Sandbox, keep_memory: bool, by: Option<Person>) -> laravel::Result<()> {
    let removed = sandbox.retire(&nano.sandbox).await;

    if let Err(error) = &removed {
        tracing::warn!(sandbox = nano.sandbox, %error, "couldn't remove a retired nano's computer, will try again");
    }

    let nano_id = nano.id;

    let (name, space_id) = (nano.sandbox.clone(), nano.space_id);

    let groups = groups::with(nano_id).await?;
    let shared = guests::shared_by(nano_id).await?;
    let deleted = db::transaction(async |_tx| {
        if keep_memory {
            update!(Memory::query().filter(Memory::nano_id.eq(nano.id)) {
                nano_id: None::<u64>,
            })
            .await?;
        }

        // What it used stays, under the name it had last...
        update!(UsageRecord::query().filter(UsageRecord::nano_id.eq(nano.id)) {
            nano_name: nano.name.clone(),
        })
        .await?;

        let aftermath = runs::on_heap(|| delegation::leave(&nano, "deleted")).await?;

        groups::leave_all(&nano).await?;
        tasks::lose(&nano).await?;
        subagents::forget(&nano, None).await?;
        groups::forget_conversation(&nano.conversation_id).await?;

        // With its space, everything in the log of that goes too...
        if let Some(person) = by {
            audit::nano_goes(&nano, person).await?;
        }

        nano.delete().await?;
        guest_chats::sweep().await?;

        Ok(aftermath)
    })
    .await;

    // It's still here, so it needs a computer after all...
    if deleted.is_err() {
        sandbox.unretire(&name).await;
    }

    deleted?.carry_out().await?;
    tasks::announce(space_id).await?;

    // Guests with an artifact of it open are out at once...
    for page_id in shared {
        laravel::resolve::<Feed>().await?.guests_changed(space_id, page_id);
    }

    for group_id in groups {
        message_queue::advance(ChatId::Group(group_id)).await?;
    }

    // Afterwards, so a file sent meanwhile has no nano to belong to and cleans up after itself...
    uploads::remove_all(nano_id).await
}

/// Remove computers that belong to nobody any more, like what `retire` couldn't. Otherwise the files stay for
/// good, and elsewhere a machine does too.
pub async fn remove_leftover_computers(sandbox: Inject<Sandbox>) -> laravel::Result<()> {
    let leftovers = db::query!(
        "SELECT * FROM computers WHERE sandbox NOT IN (SELECT sandbox FROM nanos UNION SELECT sandbox FROM coding_computers)"
    )
    .select_as::<Computer>()
    .await?;
    let names: BTreeSet<String> = leftovers.into_iter().map(|computer| computer.sandbox).collect();

    for name in names {
        if let Err(error) = sandbox.retire(&name).await {
            tracing::warn!(sandbox = name, %error, "still couldn't remove a deleted nano's computer");
        }
    }

    Ok(())
}
