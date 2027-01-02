//! What a nano does to other nanos: making them, changing them, setting them aside and stopping them, and putting
//! them together in groups.
//!
//! It may touch those that whoever it works for may, and only what's in `Wanted`. When they're asked, who
//! may use a nano, its connections and its keys are never a nano's to change.

use std::iter;

use laravel::db;
use laravel::model::update;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::actions::delegation::Aftermath;
use crate::actions::nanos::{self, Edit, Profile};
use crate::actions::{
    approvals, delegation, groups, models, nano_choices, routines, runs, shared_files, side_chats, spaces, subagents,
};
use crate::ai::ChosenModel;
use crate::models::{
    ApprovalMode, COLOR, Effort, Group, Nano, NanoChange, NanoChoice, NanoPart, PICTURES, PartName, Person, Routine,
    Run, RunStatus, User,
};
use crate::services::feed::Feed;
use crate::services::hidden::has_hidden;
use crate::services::providers::is_model_id;
use crate::services::sandbox::Sandbox;

/// How many nanos one request from the owner can lead to.
pub const MAX_MADE: u64 = 10;
/// The same for groups.
pub const MAX_GROUPS: u64 = 5;
/// As on the page.
const MAX_GROUP_NAME: usize = 60;

/// Less than a person can write, so whoever says yes can read all of it.
const MAX_INSTRUCTIONS: usize = 8_000;
const MAX_NAME: usize = 60;
const MAX_ROLE: usize = 80;
const MAX_INTRODUCTION: usize = 200;
/// How many models of one connection a nano hears about at a time. Some have hundreds.
const MODELS_NAMED: usize = 40;

/// What says to go back to what all of someone's nanos use, for the model and for how much it thinks.
const MAIN: &str = "main";

/// What a call asks for. The tools have the same names for these.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Wanted {
    pub id: Option<u64>,
    pub name: Option<String>,
    pub role: Option<String>,
    pub instructions: Option<String>,
    pub introduction: Option<String>,
    pub color: Option<String>,
    pub picture: Option<String>,
    pub model: Option<String>,
    /// Who has that model, if several do.
    pub provider: Option<String>,
    /// How much it thinks.
    pub effort: Option<String>,
    /// Which texts it read before it changes them.
    pub version: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deed {
    Create,
    Change,
    SetAside,
    BringBack,
    Stop,
}

impl Deed {
    fn of(tool: &str) -> Option<Self> {
        Some(match tool {
            "create_nano" => Self::Create,
            "change_nano" => Self::Change,
            "set_nano_aside" => Self::SetAside,
            "bring_back_nano" => Self::BringBack,
            "stop_nano" => Self::Stop,
            _ => return None,
        })
    }
}

/// A call that can work, as things are now.
struct Prepared {
    change: NanoChange,
    /// The nano it's about, unless it makes one.
    nano: Option<Nano>,
    wanted: Wanted,
    /// The connection and its model, or none for the main one.
    model: Option<Option<(u64, String)>>,
    /// The same for how much it thinks.
    effort: Option<Option<Effort>>,
}

/// Put a call into words, or say why it can't work, so nobody is asked about it for nothing. Nothing for a
/// call that isn't about managing nanos.
pub async fn of(
    maker: &Nano,
    run: &Run,
    mode: ApprovalMode,
    tool: &str,
    arguments: &Value,
) -> laravel::Result<Result<Option<NanoChange>, String>> {
    let Some(deed) = Deed::of(tool) else {
        return Ok(Ok(None));
    };
    let Ok(wanted) = serde_json::from_value(arguments.clone()) else {
        return Ok(Err("Some of the inputs can't be read.".to_owned()));
    };
    let prepared = prepare(maker, run, mode, deed, wanted).await?;

    if prepared.is_err() {
        note_limit(run, deed).await?;
    }

    Ok(prepared.map(|prepared| Some(prepared.change)))
}

/// Where a call comes from, and what whoever said yes to it saw.
pub struct Call<'a> {
    pub maker: &'a Nano,
    pub run_id: u64,
    /// Whether that was the owner.
    pub approved: bool,
    pub shown: Option<NanoChange>,
}

/// Do what a call asks for. Returns the nano as it is then.
pub async fn carry_out(call: &Call<'_>, deed: Deed, wanted: Wanted) -> laravel::Result<Nano> {
    // On the heap, because ending a nano's work goes deep and a call is already far down the stack...
    let done = match deed {
        Deed::SetAside => Box::pin(set_aside(call, wanted)).await,
        _ => Box::pin(save(call, deed, wanted)).await,
    };

    let nano = match done {
        Ok(nano) => nano,
        Err(error) => {
            if let Some(run) = Run::find(call.run_id).await? {
                note_limit(&run, deed).await?;
            }

            return Err(error);
        }
    };

    laravel::resolve::<Feed>().await?.changed(&nano);

    Ok(nano)
}

async fn save(call: &Call<'_>, deed: Deed, wanted: Wanted) -> laravel::Result<Nano> {
    let (nano, stopped) = db::transaction(async |_tx| {
        let (run, prepared) = ready(call, deed, wanted).await?;
        let mut aftermath = None;

        let nano = match prepared.nano.clone() {
            None => make(call.maker, &run, prepared).await?,
            Some(nano) if deed == Deed::Change => change(call.maker, &run, nano, prepared).await?,
            Some(mut nano) if deed == Deed::BringBack => {
                nanos::restore(&mut nano).await?;

                nano
            }
            Some(nano) => {
                let mut stopped = Aftermath::default();

                // All it does, in whichever of its chats, or setting it aside would still have to wait...
                for room in side_chats::rooms(&nano).await? {
                    stopped.add(Box::pin(runs::record_stop(&nano, room, (&run).into(), Some(&run.chain))).await?);
                }

                stopped.add(Box::pin(delegation::call_off(call.maker, &nano, &run.chain)).await?);
                aftermath = Some(stopped);

                nano
            }
        };

        Ok((nano, aftermath))
    })
    .await?;

    if let Some(aftermath) = stopped {
        Box::pin(runs::end_stopped(&nano, aftermath)).await?;
    }

    Ok(nano)
}

/// Its work has to end first, as when a person does this, so nothing of the nano runs meanwhile.
async fn set_aside(call: &Call<'_>, wanted: Wanted) -> laravel::Result<Nano> {
    // Before anything of it is stopped for this...
    let (run, prepared) = ready(call, Deed::SetAside, wanted.clone()).await?;
    let nano = prepared.nano.ok_or_else(not_there)?;

    let Some(_worker) = subagents::hold(&nano, &run).await? else {
        return Err(laravel::abort_with(
            409,
            format!(
                "{} is at work. Stop it with stop_nano first, or wait until it's done.",
                nano.name
            ),
        ));
    };

    let aftermath: Aftermath = db::transaction(async |_tx| {
        ready(call, Deed::SetAside, wanted).await?;

        nanos::record_archive(&nano).await
    })
    .await?;

    let sandbox = laravel::resolve::<Sandbox>().await?;
    nanos::end_archived(&nano, &sandbox, aftermath).await?;

    Nano::find_or_fail(nano.id).await
}

/// Look at a call once more, right before it's saved. A lot may have changed since someone said yes, and
/// that yes was only for what they saw.
async fn ready(call: &Call<'_>, deed: Deed, wanted: Wanted) -> laravel::Result<(Run, Prepared)> {
    let run = shared_files::still_running(call.run_id).await?;
    let mode = approvals::mode(call.maker, (&run).into(), Some(&run)).await?;
    let prepared = prepare(call.maker, &run, mode, deed, wanted)
        .await?
        .map_err(|reason| laravel::abort_with(422, reason))?;

    if call.shown.as_ref().is_some_and(|shown| *shown != prepared.change) || call.approved && call.shown.is_none() {
        return Err(laravel::abort_with(
            409,
            "Something about this changed since it was looked at, so nothing was done. Look at the nano with \
             list_nanos, then try again.",
        ));
    }

    if prepared.change.for_owner.is_some() && !call.approved {
        return Err(laravel::abort_with(
            403,
            "Your owner wants to be asked about this. Try it again.",
        ));
    }

    Ok((run, prepared))
}

/// Look at what a call asks for, without doing any of it.
async fn prepare(
    maker: &Nano,
    run: &Run,
    mode: ApprovalMode,
    deed: Deed,
    wanted: Wanted,
) -> laravel::Result<Result<Prepared, String>> {
    let person = Person::from(run);
    let maker = Nano::find_or_fail(maker.id).await?;

    if maker.archived_at.is_some() || !maker.manages {
        return Ok(Err(
            "You can't manage other nanos any more. Your owner turned that off.".to_owned(),
        ));
    }

    // What whoever it works for may not do, it may not do for them...
    if spaces::role(person, maker.space_id).await?.is_none() {
        return Ok(Err("Your owner isn't in this space any more.".to_owned()));
    }

    let nano = match (deed, wanted.id) {
        (Deed::Create, _) => None,
        (_, id) => match find(&maker, id).await? {
            Ok(nano) => Some(nano),
            Err(reason) => return Ok(Err(reason)),
        },
    };

    if let Err(reason) = fits(deed, nano.as_ref()) {
        return Ok(Err(reason));
    }

    let wanted = match read(wanted) {
        Ok(wanted) => wanted,
        Err(reason) => return Ok(Err(reason)),
    };

    if let Some(reason) = why_not(&maker, run, deed, nano.as_ref(), &wanted).await? {
        return Ok(Err(reason));
    }

    let model = match &wanted.model {
        Some(model) => match pick(person, model, wanted.provider.as_deref()).await? {
            Ok(model) => Some(model),
            Err(reason) => return Ok(Err(reason)),
        },
        None => None,
    };
    let effort = match wanted.effort.as_deref().map(read_effort).transpose() {
        Ok(effort) => effort,
        Err(reason) => return Ok(Err(reason)),
    };
    let parts = match deed {
        Deed::Create | Deed::Change => parts(nano.as_ref(), person, &wanted, model.as_ref(), effort).await?,
        _ => Vec::new(),
    };

    if deed == Deed::Change && parts.is_empty() {
        return Ok(Err("That's how it is already, so there's nothing to change.".to_owned()));
    }

    let for_owner = match &nano {
        Some(nano) if parts.iter().any(|part| part.what.is_text()) => {
            let own = approvals::own_mode(nano, person).await?;

            // Its new words would be followed with more freedom than whoever wrote them has...
            (mode.stricter(own) != own).then(|| {
                format!(
                    "{} asks you less often than this nano does, so this one is yours.",
                    nano.name
                )
            })
        }
        _ => None,
    };
    let changes = |what| parts.iter().any(|part| part.what == what);
    let user = User::find_or_fail(person.id()).await?;
    let usual = user.model_connection_id.zip(user.model_name.clone());
    let is_special = matches!(&model, Some(Some(_)) if model != Some(usual)) && changes(PartName::Model)
        || matches!(effort, Some(Some(_)) if effort != Some(user.effort)) && changes(PartName::Effort);
    // They pay for it, and its provider reads all that the nano does...
    let for_owner = for_owner.or_else(|| {
        (is_special && mode != ApprovalMode::Never).then(|| {
            "It would use another model, or think more or less, than you chose for all your nanos, so this one is \
             yours."
                .to_owned()
        })
    });

    Ok(Ok(Prepared {
        change: NanoChange {
            nano: nano.as_ref().map(|nano| nano.id),
            name: match &nano {
                Some(nano) => nano.name.clone(),
                None => wanted.name.clone().unwrap_or_default(),
            },
            parts,
            for_owner,
        },
        nano,
        wanted,
        model,
        effort,
    }))
}

/// Another nano as a call names it. The owner may have said yes to the name they saw, so that has to be right too.
#[derive(Clone, Debug, Serialize, Deserialize, laravel::ai::Schema)]
pub struct Other {
    /// Its id, from `list_nanos`.
    pub id: u64,
    /// The name it has now.
    pub name: String,
}

/// The nano that a routine is for, or that comes into a group, if whoever does that still leads others.
pub async fn other(maker: &Nano, person: Person, other: &Other) -> laravel::Result<Nano> {
    let maker = leads(maker, person).await?;

    find(&maker, Some(other.id))
        .await?
        .and_then(|nano| {
            if nano.name != other.name.trim() {
                Err(format!(
                    "The nano with the id {} is called something else. Look with list_nanos.",
                    other.id
                ))
            } else if nano.archived_at.is_some() {
                Err(format!("{} is set aside. Bring it back first.", nano.name))
            } else {
                Ok(nano)
            }
        })
        .map_err(|reason| laravel::abort_with(422, reason))
}

/// This nano as it is now, if it may still manage others for this person.
async fn leads(maker: &Nano, person: Person) -> laravel::Result<Nano> {
    let maker = Nano::find_or_fail(maker.id).await?;

    if maker.archived_at.is_some() || !maker.manages {
        return Err(laravel::abort_with(
            403,
            "You can't manage other nanos any more. Your owner turned that off.",
        ));
    }

    if spaces::role(person, maker.space_id).await?.is_none() {
        return Err(laravel::abort_with(403, "Your owner isn't in this space any more."));
    }

    Ok(maker)
}

/// Put nanos in a new group, with the one that makes it.
pub async fn make_group(maker: &Nano, run_id: u64, name: &str, nanos: &[Other]) -> laravel::Result<Group> {
    let run = shared_files::still_running(run_id).await?;
    let person = Person::from(&run);
    let name = group_name(name)?;
    let since = delegation::beginning(&run).await?.created_at;
    let made = Group::query()
        .filter(Group::creator_id.eq(person.id()))
        .filter(Group::created_at.ge(since))
        .count()
        .await?;

    if made >= MAX_GROUPS {
        return Err(laravel::abort_with(
            422,
            format!("That's {MAX_GROUPS} new groups for one request, which is the most. Use one that's there."),
        ));
    }

    let mut ids = vec![maker.id];
    ids.extend(others(maker, person, nanos).await?);
    refused(groups::refuse_size(ids.len()).map_or(Ok(()), Err))?;
    let group = refused(groups::start(maker.space_id, person, &name, &ids).await?)?;
    laravel::resolve::<Feed>().await?.space_changed(group.space_id);

    Ok(group)
}

/// What a call changes about a group.
pub struct Regrouping {
    pub name: Option<String>,
    pub add: Vec<Other>,
    pub take_out: Vec<Other>,
}

/// Change a group that this nano is in.
pub async fn change_group(
    maker: &Nano,
    run_id: u64,
    id: u64,
    current_name: &str,
    change: &Regrouping,
) -> laravel::Result<Group> {
    let run = shared_files::still_running(run_id).await?;
    let person = Person::from(&run);
    leads(maker, person).await?;
    let mut group = own_group(maker, id, current_name).await?;
    let name = change.name.as_deref().map(group_name).transpose()?;
    let join = others(maker, person, &change.add).await?;
    let leave = others(maker, person, &change.take_out).await?;

    if name.is_none() && join.is_empty() && leave.is_empty() {
        return Err(laravel::abort_with(422, "Say what to change."));
    }

    // On the heap, because ending work goes deep and a call is already far down the stack...
    refused(Box::pin(groups::change(&mut group, person, name.as_deref(), &join, &leave)).await?)?;
    laravel::resolve::<Feed>().await?.space_changed(group.space_id);

    Ok(group)
}

/// A group that this nano is in, by the ID and the name that the owner saw.
pub async fn own_group(nano: &Nano, id: u64, name: &str) -> laravel::Result<Group> {
    let is_in = groups::with(nano.id).await?.contains(&id);

    Group::find(id)
        .await?
        .filter(|group| is_in && group.name == name.trim())
        .ok_or_else(|| laravel::abort_with(404, "You're in no group with that id and name. Look with list_nanos."))
}

async fn others(maker: &Nano, person: Person, named: &[Other]) -> laravel::Result<Vec<u64>> {
    let mut ids = Vec::with_capacity(named.len());
    leads(maker, person).await?;

    for one in named {
        let nano = other(maker, person, one).await?;

        if !ids.contains(&nano.id) {
            ids.push(nano.id);
        }
    }

    Ok(ids)
}

fn group_name(name: &str) -> laravel::Result<String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");

    if name.is_empty() || name.chars().count() > MAX_GROUP_NAME || has_hidden(&name) {
        return Err(laravel::abort_with(
            422,
            format!("Give the group a name of up to {MAX_GROUP_NAME} characters that people can see."),
        ));
    }

    Ok(name)
}

fn refused<T>(done: Result<T, String>) -> laravel::Result<T> {
    done.map_err(|reason| laravel::abort_with(422, reason))
}

async fn find(maker: &Nano, id: Option<u64>) -> laravel::Result<Result<Nano, String>> {
    let Some(id) = id else {
        return Ok(Err("Say which nano, by its id from list_nanos.".to_owned()));
    };

    if id == maker.id {
        return Ok(Err(
            "That's you. Only your owner can change you, in your profile.".to_owned()
        ));
    }

    let nano = Nano::find(id).await?.filter(|nano| nano.space_id == maker.space_id);

    Ok(nano.ok_or_else(|| "None of the other nanos has that id. Look with list_nanos.".to_owned()))
}

/// Whether a nano is where this can be done to it.
fn fits(deed: Deed, nano: Option<&Nano>) -> Result<(), String> {
    let Some(nano) = nano else { return Ok(()) };
    let name = &nano.name;

    match (deed, nano.archived_at.is_some()) {
        (Deed::BringBack, false) => Err(format!("{name} isn't set aside.")),
        (Deed::SetAside, true) => Err(format!("{name} is set aside already.")),
        (Deed::Change | Deed::Stop, true) => Err(format!("{name} is set aside. Bring it back first.")),
        _ => Ok(()),
    }
}

/// The inputs as they'd be saved.
fn read(wanted: Wanted) -> Result<Wanted, String> {
    let line = |text: String| text.split_whitespace().collect::<Vec<_>>().join(" ");
    let wanted = Wanted {
        name: wanted.name.map(line),
        role: wanted.role.map(line),
        instructions: wanted.instructions.map(|text| text.trim().to_owned()),
        introduction: wanted.introduction.map(line),
        color: wanted.color.map(|color| color.to_ascii_lowercase()),
        // Models often send an empty one instead of none...
        model: wanted.model.map(line).filter(|model| !model.is_empty()),
        provider: wanted.provider.map(line).filter(|provider| !provider.is_empty()),
        effort: wanted
            .effort
            .map(|effort| line(effort).to_ascii_lowercase())
            .filter(|effort| !effort.is_empty()),
        ..wanted
    };
    let texts = [
        ("name", &wanted.name, MAX_NAME),
        ("role", &wanted.role, MAX_ROLE),
        ("instructions", &wanted.instructions, MAX_INSTRUCTIONS),
        ("introduction", &wanted.introduction, MAX_INTRODUCTION),
    ];

    for (what, text, max) in texts {
        let Some(text) = text else { continue };

        if text.chars().count() > max {
            return Err(format!("Keep the {what} under {max} characters."));
        }

        // Whoever says yes couldn't see them...
        if has_hidden(text) {
            return Err(format!("The {what} has hidden characters in it. Leave those out."));
        }
    }

    if wanted.name.as_ref().is_some_and(String::is_empty) {
        return Err("A nano needs a name.".to_owned());
    }

    if let Some(color) = &wanted.color
        && !is_color(color)
    {
        return Err(format!("A colour looks like {COLOR}."));
    }

    if let Some(picture) = &wanted.picture
        && !PICTURES.contains(&picture.as_str())
    {
        return Err(format!("The pictures are {}.", PICTURES.join(", ")));
    }

    if wanted.provider.is_some() && wanted.model.is_none() {
        return Err("Say which of that provider's models it should use too.".to_owned());
    }

    Ok(wanted)
}

fn is_color(text: &str) -> bool {
    text.strip_prefix('#')
        .is_some_and(|digits| digits.len() == 6 && digits.chars().all(|digit| digit.is_ascii_hexdigit()))
}

async fn why_not(
    maker: &Nano,
    run: &Run,
    deed: Deed,
    nano: Option<&Nano>,
    wanted: &Wanted,
) -> laravel::Result<Option<String>> {
    if deed == Deed::Create {
        if wanted.name.is_none() {
            return Ok(Some("A nano needs a name.".to_owned()));
        }

        if made(run).await? >= MAX_MADE {
            return Ok(Some(format!(
                "That's {MAX_MADE} new nanos for one request, which is the most. Tell your owner, who can ask you for \
                 more in a new message."
            )));
        }
    }

    if let (Deed::Change, Some(nano)) = (deed, nano)
        && wanted.instructions.is_some()
        && wanted.version.as_ref() != Some(&nano.text_version())
    {
        return Ok(Some(format!(
            "New instructions replace all of the old ones, and these changed or you haven't read them. Look at {} \
             with list_nanos and its id, then give the version you got.",
            nano.name
        )));
    }

    let Some(name) = &wanted.name else { return Ok(None) };
    let here = Nano::query()
        .filter(Nano::space_id.eq(maker.space_id))
        .filter(Nano::archived_at.is_null())
        .get()
        .await?;
    let same = here
        .iter()
        .filter(|other| nano.is_none_or(|nano| nano.id != other.id))
        .find(|other| other.name.to_lowercase() == name.to_lowercase());

    Ok(same.map(|same| {
        format!(
            "There's a nano called {} already, with the id {}. Work with that one, or pick another name.",
            same.name, same.id
        )
    }))
}

/// How many nanos the request a run works on has led to.
async fn made(run: &Run) -> laravel::Result<u64> {
    Nano::query()
        .filter(Nano::made_for.eq(run.chain.as_str()))
        .count()
        .await
}

/// Write down for the owner that no more nanos can be made for this, if that's so.
async fn note_limit(run: &Run, deed: Deed) -> laravel::Result<()> {
    if deed == Deed::Create && made(run).await? >= MAX_MADE {
        let note = format!(
            "Your nanos made {MAX_MADE} new nanos for this, which is the most for one request. If you want more, write \
             another message."
        );
        delegation::reached_limit(run.id, &note).await?;
    }

    Ok(())
}

/// One of someone's connections, as their nanos hear about it.
struct Source {
    id: u64,
    name: String,
    /// Each ID, with the text to search it by.
    models: Vec<(String, String)>,
}

/// All of this person's connections. Their models are those it was saved with, and those they typed in themselves
/// for all of their nanos or for one.
async fn sources(user: &User) -> laravel::Result<Vec<Source>> {
    let connections = models::connections(user.id).await?;
    let names = models::names_for_models(&connections);
    let typed = NanoChoice::query()
        .filter(NanoChoice::user_id.eq(user.id))
        .filter(NanoChoice::model_connection_id.is_not_null())
        .order_by(NanoChoice::id.asc())
        .get()
        .await?
        .into_iter()
        .map(|choice| choice.model_connection_id.zip(choice.model_name));
    let typed: Vec<_> = iter::once(user.model_connection_id.zip(user.model_name.clone()))
        .chain(typed)
        .flatten()
        .collect();

    Ok(connections
        .into_iter()
        .zip(names)
        .map(|(connection, name)| {
            let mut models: Vec<_> = connection
                .models
                .0
                .iter()
                .map(|model| (model.id.clone(), format!("{} {}", model.id, model.name).to_lowercase()))
                .collect();

            for (_, id) in typed.iter().filter(|(from, _)| *from == connection.id) {
                if !models.iter().any(|(known, _)| known == id) {
                    models.push((id.clone(), id.to_lowercase()));
                }
            }

            Source {
                id: connection.id,
                name,
                models,
            }
        })
        .collect())
}

fn named(sources: &[Source], id: Option<u64>) -> Option<&str> {
    let source = sources.iter().find(|source| Some(source.id) == id)?;

    Some(&source.name)
}

/// A model from this person's connections, by its ID, and by the name `list_models` has for the connection.
async fn pick(
    person: Person,
    wanted: &str,
    provider: Option<&str>,
) -> laravel::Result<Result<Option<(u64, String)>, String>> {
    if wanted == MAIN {
        return Ok(Ok(None));
    }

    let sources = sources(&User::find_or_fail(person.id()).await?).await?;
    let having: Vec<_> = sources
        .iter()
        .filter(|source| source.models.iter().any(|(id, _)| id == wanted))
        .filter(|source| provider.is_none_or(|provider| source.name.eq_ignore_ascii_case(provider)))
        .collect();

    Ok(match having[..] {
        [source] => Ok(Some((source.id, wanted.to_owned()))),
        [] => Err(format!(
            "Your owner doesn't have that model{}. Look with list_models, or use {MAIN} for the one all their nanos \
             use.",
            if provider.is_some() { " there" } else { "" }
        )),
        // Each may cost something else, and reads what the nano does. Others here may see this, so it names none...
        _ => Err(
            "Several of your owner's providers have that model. Look with list_models, and say which in provider. Ask \
             them if you don't know."
                .to_owned(),
        ),
    })
}

fn read_effort(wanted: &str) -> Result<Option<Effort>, String> {
    match wanted {
        MAIN => Ok(None),
        "low" => Ok(Some(Effort::Low)),
        "medium" => Ok(Some(Effort::Medium)),
        "high" => Ok(Some(Effort::High)),
        _ => Err(format!(
            "The effort is low, medium or high, or {MAIN} for what all your owner's nanos go by."
        )),
    }
}

/// The models this person's nanos can use, and what those without their own go by. Only the ones with all of the
/// words in `search`, if there are any.
pub async fn look_at_models(maker: &Nano, person: Person, search: &str) -> laravel::Result<Value> {
    leads(maker, person).await?;

    let user = User::find_or_fail(person.id()).await?;
    let main = models::main_model(&user).await?;
    let search = search.to_lowercase();
    let words: Vec<_> = search.split_whitespace().collect();
    let sources = sources(&user).await?;
    let connections: Vec<_> = sources
        .iter()
        .map(|source| {
            let fitting: Vec<_> = source
                .models
                .iter()
                // Whoever runs the provider wrote these, so nothing but IDs gets through...
                .filter(|(id, text)| is_model_id(id) && words.iter().all(|word| text.contains(word)))
                .map(|(id, _)| id)
                .collect();

            json!({
                "provider": source.name,
                "models": &fitting[..fitting.len().min(MODELS_NAMED)],
                "not_shown": fitting.len().saturating_sub(MODELS_NAMED),
            })
        })
        .collect();
    let main = json!({
        "model": main.name(),
        "provider": named(&sources, user.model_connection_id),
        "effort": user.effort,
    });

    Ok(json!({ "main": main, "connections": connections }))
}

/// Whether a nano was told how much to think and its model may not take that. Not all do, and some nobody knows.
pub async fn may_ignore_effort(nano: &Nano, person: Person) -> bool {
    ChosenModel::of(nano, person)
        .await
        .is_ok_and(|model| !model.takes_effort())
}

/// What each part says now and after. Only those that change, and for a new nano all there is.
async fn parts(
    nano: Option<&Nano>,
    person: Person,
    wanted: &Wanted,
    model: Option<&Option<(u64, String)>>,
    effort: Option<Option<Effort>>,
) -> laravel::Result<Vec<NanoPart>> {
    let now = |text: fn(&Nano) -> &str| nano.map(|nano| text(nano).to_owned());
    let mut parts = vec![
        (PartName::Name, now(|nano| &nano.name), wanted.name.clone()),
        (PartName::Role, now(|nano| &nano.role), wanted.role.clone()),
        (
            PartName::Instructions,
            now(|nano| &nano.job),
            wanted.instructions.clone(),
        ),
        (
            PartName::Introduction,
            now(|nano| &nano.introduction),
            wanted.introduction.clone(),
        ),
        (PartName::Color, now(|nano| &nano.color), wanted.color.clone()),
        (
            PartName::Picture,
            now(|nano| nano.picture.as_deref().map_or("", picture_name)),
            wanted.picture.clone(),
        ),
    ];

    let choice = match nano {
        Some(nano) if model.is_some() || effort.is_some() => Some(nano_choices::of(nano, person).await?),
        _ => None,
    };

    if let Some(model) = model {
        let groups = models::groups(person.id()).await?;
        // With who gets to read it all, since two of them can have the same one...
        let shown = |picked: Option<(u64, String)>| match picked {
            Some((connection_id, name)) => match groups.iter().find(|group| group.connection_id == connection_id) {
                Some(group) => format!("{name}, {}", group.label),
                None => name,
            },
            None => "The one all your nanos use".to_owned(),
        };
        let before = choice
            .as_ref()
            .map(|choice| shown(choice.model_connection_id.zip(choice.model_name.clone())));
        parts.push((PartName::Model, before, Some(shown(model.clone()))));
    }

    if let Some(effort) = effort {
        let shown = |effort: Option<Effort>| {
            match effort {
                Some(Effort::Low) => "Low",
                Some(Effort::Medium) => "Medium",
                Some(Effort::High) => "High",
                None => "Same as all your nanos",
            }
            .to_owned()
        };
        let before = choice.as_ref().map(|choice| shown(choice.effort));
        parts.push((PartName::Effort, before, Some(shown(effort))));
    }

    Ok(parts
        .into_iter()
        .filter_map(|(what, before, after)| {
            let after = after.filter(|after| before.as_deref().unwrap_or_default() != after)?;

            Some(NanoPart { what, before, after })
        })
        .collect())
}

/// One that someone gave it has a key instead of a name.
fn picture_name(picture: &str) -> &str {
    if PICTURES.contains(&picture) {
        picture
    } else {
        "a picture of its own"
    }
}

async fn make(maker: &Nano, run: &Run, prepared: Prepared) -> laravel::Result<Nano> {
    let person = Person::from(run);
    let user = User::find_or_fail(person.id()).await?;
    let Prepared {
        wanted, model, effort, ..
    } = prepared;
    let count = Nano::query().filter(Nano::space_id.eq(maker.space_id)).count().await?;
    let (color, glyph) = nanos::look(usize::try_from(count)?);
    let profile = Profile {
        name: wanted.name.unwrap_or_default(),
        role: wanted.role.unwrap_or_default(),
        job: wanted.instructions.unwrap_or_default(),
        color: wanted.color.unwrap_or_else(|| color.to_owned()),
        glyph,
        picture: wanted.picture,
    };
    let mut nano = nanos::hire(&user, maker.space_id, profile).await?;

    update!(nano {
        introduction: wanted.introduction.unwrap_or_default(),
        introduction_by: Some(person.id()),
        written_by_nano: Some(maker.name.clone()),
        made_for: Some(run.chain.clone()),
    })
    .await?;

    if let Some(Some(model)) = model {
        nano_choices::set_model(&nano, person, Some(model)).await?;
    }

    if let Some(Some(effort)) = effort {
        nano_choices::set_effort(&nano, person, Some(effort)).await?;
    }

    // Or a nano that has to ask could make itself one that doesn't...
    let mode = approvals::mode(maker, person, Some(run)).await?;

    if mode.stricter(user.approval_mode) != user.approval_mode {
        nano_choices::set_mode(&nano, person, Some(mode)).await?;
    }

    Ok(nano)
}

async fn change(maker: &Nano, run: &Run, nano: Nano, prepared: Prepared) -> laravel::Result<Nano> {
    let person = Person::from(run);
    let Prepared {
        wanted,
        model,
        effort,
        change,
        ..
    } = prepared;
    let edit = Edit {
        name: wanted.name,
        role: wanted.role,
        job: wanted.instructions,
        introduction: wanted.introduction,
        color: wanted.color,
        picture: wanted.picture.map(Some),
        ..Edit::default()
    };
    let mut nano = nanos::write(&nano, person, &edit).await?;

    if change.parts.iter().any(|part| part.what.is_text()) {
        update!(nano {
            written_by_nano: Some(maker.name.clone()),
        })
        .await?;
    }

    if let Some(model) = model {
        nano_choices::set_model(&nano, person, model).await?;
    }

    if let Some(effort) = effort {
        nano_choices::set_effort(&nano, person, effort).await?;
    }

    Ok(nano)
}

fn not_there() -> laravel::Error {
    laravel::abort_with(404, "None of the other nanos has that id.")
}

/// Every nano here, for one that manages them, or all about a single one. Also returns whether any of it is
/// in the words of someone other than the person it works for.
pub async fn look(maker: &Nano, person: Person, id: Option<u64>) -> laravel::Result<(Value, bool)> {
    let found = match id {
        Some(id) => vec![
            Nano::find(id)
                .await?
                .filter(|nano| nano.space_id == maker.space_id)
                .ok_or_else(not_there)?,
        ],
        None => {
            Nano::query()
                .filter(Nano::space_id.eq(maker.space_id))
                .order_by(Nano::id.asc())
                .get()
                .await?
        }
    };
    let user = User::find_or_fail(person.id()).await?;
    let main = models::main_model(&user).await?;
    let sources = sources(&user).await?;
    let mut by_others = false;
    let mut described = Vec::with_capacity(found.len());

    for nano in &found {
        let routines = Routine::query().filter(Routine::nano_id.eq(nano.id)).get().await?;
        by_others |= nano.is_described_by_others(person)
            || routines
                .iter()
                .any(|routine| routine.is_marked() || Person::from(routine) != person);

        let mut about = card(maker, person, nano, &routines).await?;
        let own = nano_choices::of(nano, person).await?;
        let (model, from) = match own.model_connection_id.zip(own.model_name.as_deref()) {
            Some((from, model)) => (Some(model), Some(from)),
            None => (main.name(), user.model_connection_id),
        };
        about["model"] = json!(model);
        about["provider"] = json!(named(&sources, from));
        about["effort"] = json!(own.effort.or(user.effort));

        if id.is_some() {
            about["instructions"] = json!(nano.job);
            about["version"] = json!(nano.text_version());
        }

        described.push(about);
    }

    let mut found = json!({ "nanos": described });

    if id.is_none() {
        let ids = groups::with(maker.id).await?;
        let mut its = Vec::with_capacity(ids.len());

        for group in Group::query()
            .filter(Group::id.is_in(ids))
            .order_by(Group::id.asc())
            .get()
            .await?
        {
            by_others |= group.name_by != Some(person.id());
            let names: Vec<_> = groups::names(group.id)
                .await?
                .into_iter()
                .map(|(_, name)| name)
                .collect();
            its.push(json!({ "id": group.id, "name": group.name, "nanos": names }));
        }

        found["your_groups"] = json!(its);
    }

    Ok((found, by_others))
}

async fn card(maker: &Nano, person: Person, nano: &Nano, routines: &[Routine]) -> laravel::Result<Value> {
    let mut unfinished = runs::unfinished(vec![nano.id]).await?;
    // That guests write to it is only for whoever pays for them...
    unfinished.retain(|run| run.guest_id.is_none());
    let questions = unfinished
        .iter()
        .filter(|run| run.status == RunStatus::Waiting && Person::from(*run) == person)
        .count();
    let is_at_work = unfinished.iter().any(|run| run.status != RunStatus::Waiting);
    let latest = Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .filter(Run::nanos_own())
        .filter(Run::status.is_in([RunStatus::Completed, RunStatus::Failed, RunStatus::Stopped]))
        .order_by(Run::id.desc())
        .first()
        .await?;
    let zone = routines::zone(person).await?;
    let when = |at: laravel::time::Timestamp| {
        at.to_zoned_datetime(zone.clone())
            .strftime("%Y-%m-%dT%H:%M")
            .to_string()
    };

    Ok(json!({
        "id": nano.id,
        "is_you": nano.id == maker.id,
        "name": nano.name,
        "role": nano.role,
        "introduction": nano.introduction,
        "color": nano.color,
        "picture": nano.picture.as_deref().map(picture_name),
        "state": if nano.archived_at.is_some() {
            "set aside"
        } else if is_at_work {
            "at work"
        } else if questions > 0 {
            "waiting for your owner"
        } else {
            "free"
        },
        "questions_for_your_owner": questions,
        "last_work": latest.map(|run| json!({ "ended": when(run.updated_at), "how": run.status })),
        "routines": routines
            .iter()
            .map(|routine| json!({
                "name": routine.name,
                "active": routine.active,
                "next": routine.next_run_at.map(when),
            }))
            .collect::<Vec<_>>(),
    }))
}
