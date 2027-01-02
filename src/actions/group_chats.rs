use std::collections::HashMap;

use laravel::ai::Role;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::actions::chats::{self, Card, Earlier, Work};
use crate::actions::delegation::Teamwork;
use crate::actions::groups::{self, Face, PASS};
use crate::actions::message_queue::{self, Queue};
use crate::actions::replies::{self, Quote, Within};
use crate::actions::subagents::{self, Shown};
use crate::actions::transcripts::{Draft, Entry, SubagentCalls, Transcript};
use crate::actions::uploads::Sent;
use crate::actions::{people, pull_comments, pull_requests, questions, runs, shared_files};
use crate::models::{ChatId, Exchange, ExchangeStatus, Group, GroupMessage, Nano, Person, Run, RunStatus, Trigger};
use crate::services::runner::Runner;
use crate::services::sandbox::Sandbox;

const MAX_MESSAGES: u64 = 200;

/// How many messages to show on each side of an earlier one.
const AROUND: u64 = 20;

/// Everything a group's page shows.
#[derive(Serialize)]
pub struct GroupChat {
    lines: Vec<Line>,
    /// How the runs behind the lines went, by their ID.
    runs: HashMap<u64, Work>,
    members: Vec<Seated>,
    teamwork: Teamwork,
    subagents: Vec<Shown>,
    pulls: Vec<pull_requests::Shown>,
    /// The nano whose question the owner's next message answers, unless it names someone.
    asking: Option<u64>,
    /// Everyone read the latest message, and nobody had anything to say.
    quiet: bool,
    /// What a nano writes to stay out of it, so a page can hide that while it's written.
    pass: &'static str,
    /// What whoever is looking has queued.
    queue: Queue,
}

/// One thing in the chat, and whose it is.
#[derive(Serialize)]
pub struct Line {
    /// None for a person, and for a nano that was deleted.
    nano_id: Option<u64>,
    /// The nano's name when it said this. None for a person.
    author: Option<String>,
    /// Who a person's message went to, or who a nano gave a turn by naming it.
    recipients: Vec<u64>,
    /// Whether a person's message was only for the other people.
    for_people: bool,
    #[serde(flatten)]
    entry: Entry,
}

/// One nano in the group, and what it's doing here.
#[derive(Serialize)]
struct Seated {
    #[serde(flatten)]
    face: Face,
    archived: bool,
    working: bool,
    /// Whether its computer is starting, which can take minutes.
    starting_computer: bool,
    draft: Draft,
    /// What it waits for here, oldest first.
    cards: Vec<Card>,
    error: Option<String>,
    /// Something to know about its latest run here, though it didn't fail.
    note: Option<String>,
}

impl GroupChat {
    /// The pages it names, and whether it shows a card with some of each.
    pub fn pages(&self) -> HashMap<u64, bool> {
        let made = self.lines.iter().map(|line| &line.entry);
        let written = self.members.iter().flat_map(|member| member.draft.tools.iter());

        chats::saved_pages(made, written)
    }
}

/// The group's chat as this person may see it, like `chats::load`.
pub async fn load(group: &Group, viewer: impl Into<Person>) -> laravel::Result<GroupChat> {
    let viewer = viewer.into();
    let runner = laravel::resolve::<Runner>().await?;
    let sandbox = laravel::resolve::<Sandbox>().await?;
    let queue = message_queue::load(ChatId::Group(group.id), viewer).await?;
    let unfinished = groups::unfinished(group).await?;
    let mut messages = GroupMessage::query()
        .filter(GroupMessage::group_id.eq(group.id))
        .order_by(GroupMessage::id.desc())
        .limit(MAX_MESSAGES)
        .get()
        .await?;
    messages.reverse();

    let start = messages.first().map(|message| message.created_at);
    let quiet = is_quiet(messages.last()).await?;
    let mut timeline: Vec<(Timestamp, u8, Line)> = Vec::new();
    let mut skills = Vec::new();
    let mut seated = Vec::new();
    let mut here = Vec::new();
    let mut run_ids = Vec::new();
    let (mut exchange_ids, mut calls) = (Vec::new(), SubagentCalls::default());

    for (seat, nano) in groups::members(group).await? {
        let nano = Nano {
            conversation_id: seat.conversation_id,
            ..nano
        };
        let transcript = Transcript::load(&nano).await?;
        let latest = runs::latest(&nano, ChatId::Group(group.id)).await?;
        run_ids.extend(transcript.every_run());
        run_ids.extend(latest.as_ref().map(|run| run.id));
        here.push((nano, transcript, latest));
    }

    let nano_ids: Vec<u64> = here.iter().map(|(nano, ..)| nano.id).collect();
    let writers = people::writers(&run_ids).await?;
    let shown = Run::query()
        .filter(Run::group_id.eq(group.id))
        .filter(Run::id.is_in(run_ids))
        .get()
        .await?;
    let may_pass = shown.iter().filter(|run| run.may_pass).map(|run| run.id).collect();
    let runs: HashMap<_, _> = shown.into_iter().map(|run| (run.id, Work::from(run))).collect();

    for (nano, transcript, latest) in here {
        let mine: Vec<Run> = unfinished
            .iter()
            .filter(|run| run.nano_id == nano.id && run.is_nanos_own())
            .cloned()
            .collect();
        let working = mine.iter().any(|run| run.status != RunStatus::Waiting);
        let latest = latest.filter(|_| !working);
        let other = latest
            .as_ref()
            .and_then(|run| writers.get(&run.id))
            .filter(|writer| writer.person_id != viewer.id())
            .map(|writer| writer.name.clone());
        let (error, note) = chats::how_it_went(latest, other);

        exchange_ids.extend(transcript.exchange_ids());
        calls.add(transcript.subagent_calls());
        skills.extend(transcript.picked_skills());
        timeline.extend(
            transcript
                .steps(viewer, &writers, &may_pass)
                .into_iter()
                .filter(|(at, _)| start.is_some_and(|start| *at >= start))
                .map(|(at, entry)| {
                    let line = Line {
                        nano_id: Some(nano.id),
                        author: Some(nano.name.clone()),
                        recipients: Vec::new(),
                        for_people: false,
                        entry,
                    };

                    (at, 1, line)
                }),
        );

        seated.push(Seated {
            archived: nano.archived_at.is_some(),
            working,
            starting_computer: sandbox.starting(&nano.sandbox).is_some(),
            draft: runner.draft(nano.id, ChatId::Group(group.id)).seen_by(viewer),
            cards: chats::cards(&nano, &mine, viewer).await?,
            error,
            note,
            face: Face::from(nano),
        });
    }

    let skills = by_message(skills).await?;
    timeline.extend(lines_of(group, messages, skills, viewer).await?);
    questions::fill(timeline.iter_mut().map(|(_, _, line)| &mut line.entry), viewer).await?;
    timeline.sort_by_key(|(at, order, _)| (*at, *order));

    let pulls = pull_requests::shown(viewer, runs.keys().copied().collect()).await?;

    Ok(GroupChat {
        runs,
        pulls,
        lines: timeline.into_iter().map(|(_, _, line)| line).collect(),
        members: seated,
        teamwork: Teamwork::load(&nano_ids, Some(group.id), exchange_ids, viewer).await?,
        subagents: subagents::shown(calls, nano_ids, Some(group.id), viewer).await?,
        asking: groups::asking(group, viewer).await?.and_then(|asked| asked.nano_id()),
        quiet,
        pass: PASS,
        queue,
    })
}

/// What was said around a message that `load` leaves out. Nothing if it's gone, or `load` has it. What nanos did on
/// the way to their answers isn't here.
pub async fn around(group: &Group, viewer: impl Into<Person>, key: &str) -> laravel::Result<Option<Earlier<Line>>> {
    let Some(id) = replies::group_message_of(key) else {
        return Ok(None);
    };
    let messages = || GroupMessage::query().filter(GroupMessage::group_id.eq(group.id));
    let latest = messages()
        .order_by(GroupMessage::id.desc())
        .limit(MAX_MESSAGES)
        .get()
        .await?;
    let Some(next) = latest.last().map(|message| message.id).filter(|next| id < *next) else {
        return Ok(None);
    };

    let mut part = messages()
        .filter(GroupMessage::id.le(id))
        .order_by(GroupMessage::id.desc())
        .limit(AROUND)
        .get()
        .await?;

    if part.first().is_none_or(|message| message.id != id) {
        return Ok(None);
    }

    part.reverse();

    let mut after = messages()
        .filter(GroupMessage::id.gt(id))
        .filter(GroupMessage::id.lt(next))
        .order_by(GroupMessage::id.asc())
        .limit(AROUND + 1)
        .get()
        .await?;
    let gap_after = after.len() as u64 > AROUND;
    after.truncate(AROUND as usize);
    part.extend(after);

    let lines = lines_of(group, part, HashMap::new(), viewer.into()).await?;

    Ok(Some(Earlier {
        entries: lines.into_iter().map(|(_, _, line)| line).collect(),
        runs: HashMap::new(),
        pulls: Vec::new(),
        exchanges: Vec::new(),
        before: Some(replies::key_of_group_message(next)),
        gap_before: false,
        gap_after,
    }))
}

/// These messages, as this person sees them. `skills` has the ones that went along, by message.
async fn lines_of(
    group: &Group,
    messages: Vec<GroupMessage>,
    mut skills: HashMap<u64, String>,
    viewer: Person,
) -> laravel::Result<Vec<(Timestamp, u8, Line)>> {
    let writers = groups::writers(&messages).await?;
    let mut files = shared_files::shown_with(group.id, messages.iter().map(|message| message.id).collect()).await?;
    let keys: Vec<String> = messages
        .iter()
        .flat_map(|message| message.replies.iter())
        .map(|reply| reply.key.clone())
        .collect();
    let quotes = replies::quotes(Within::Group(group.id), viewer, keys.iter().map(String::as_str)).await?;

    Ok(messages
        .into_iter()
        .map(|message| {
            let files = files.remove(&message.id).unwrap_or_default();
            let skill = skills.remove(&message.id);
            let is_others = message.author.is_none() && !message.is_theirs(viewer);
            let writer = is_others.then(|| writers.name(&message).to_owned());
            let replies = match &message.pull_comments {
                Some(comments) => pull_comments::shown(comments),
                None => replies::shown(&message.replies, &quotes),
            };

            said(message, writer, skill, files, replies)
        })
        .collect())
}

/// A message in the group. On the same instant, a person's comes before what it set off, and a
/// nano's comes after the steps that led to it.
fn said(
    message: GroupMessage,
    writer: Option<String>,
    skill: Option<String>,
    files: Vec<Sent>,
    replies: Vec<Quote>,
) -> (Timestamp, u8, Line) {
    let by_nano = message.author.is_some();
    // Files without a message are listed in its place, for whoever only sees the text...
    let is_list =
        !files.is_empty() && message.text == shared_files::listed(files.iter().map(|file| file.name.as_str()));
    let line = Line {
        nano_id: message.nano_id,
        author: message.author,
        recipients: message.recipients.0,
        for_people: message.for_people,
        entry: Entry::Said {
            key: replies::key_of_group_message(message.id),
            by: if by_nano { Role::Assistant } else { Role::User },
            writer,
            text: if is_list { String::new() } else { message.text },
            trigger: Trigger::Group,
            exchange_id: None,
            routine: None,
            skill,
            forwarded: false,
            picked: message.picked,
            files,
            replies,
            at: message.created_at,
        },
    };

    (message.created_at, if by_nano { 2 } else { 0 }, line)
}

/// The skill that went along with each of the owner's messages, from the runs that got one.
async fn by_message(skills: Vec<(u64, String)>) -> laravel::Result<HashMap<u64, String>> {
    let mut by_run: HashMap<u64, String> = skills.into_iter().collect();
    let runs = Run::query()
        .filter(Run::id.is_in(by_run.keys().copied().collect::<Vec<_>>()))
        .get()
        .await?;

    Ok(runs
        .into_iter()
        .filter_map(|run| Some((run.group_message_id?, by_run.remove(&run.id)?)))
        .collect())
}

/// Whether everyone who read the latest message is done with it, and nobody said anything.
async fn is_quiet(latest: Option<&GroupMessage>) -> laravel::Result<bool> {
    let Some(message) = latest.filter(|message| message.author.is_none()) else {
        return Ok(false);
    };
    let Some(run) = Run::query()
        .filter(Run::group_message_id.eq(message.id))
        .first()
        .await?
    else {
        return Ok(false);
    };

    // One may still wait for another nano's answer, and speak up then...
    let is_open = Exchange::query()
        .filter(Exchange::chain.eq(run.chain.as_str()))
        .filter(Exchange::status.eq(ExchangeStatus::Open))
        .exists()
        .await?;
    let runs = Run::query()
        .filter(Run::chain.eq(run.chain))
        .filter(Run::group_id.eq(message.group_id))
        .get()
        .await?;

    Ok(!is_open && runs.iter().all(|run| run.status == RunStatus::Completed))
}
