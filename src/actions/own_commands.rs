//! What nanos run on people's own computers. A command is saved before it's sent, and never sent twice. After a break
//! in the line, the computer is only asked what became of it.

use std::collections::HashMap;
use std::time::Duration;

use laravel::db;
use laravel::model::{create, update};
use laravel::time::SignedDuration;
use serde_json::Value;
use tokio::time::{Instant, timeout_at};
use uuid::Uuid;

use crate::actions::awaited_commands::Shown;
use crate::actions::delegation::Aftermath;
use crate::actions::own_computers;
use crate::models::{
    AskedComputer, CheckResult, Nano, OwnCommand, OwnCommandState, OwnComputer, Person, Room, Run, Trigger,
};
use crate::services::own_computers::Lines;
use crate::services::own_computers::protocol::{Report, Start, State, ToComputer};

/// How many may run at once on one computer.
const AT_ONCE: u64 = 10;
/// How long they're kept.
const KEPT: SignedDuration = SignedDuration::from_hours(30 * 24);
/// How long a connected computer has to answer.
const ANSWERS_WITHIN: Duration = Duration::from_secs(5);
/// What a computer can send is limited too, but not by us.
const MOST_CHARS: usize = 70_000;

/// Whether nanos can use these computers in a run: in their own chats with someone, and in that person's routines.
pub fn can_run(run: &Run) -> bool {
    run.is_in_own_chat() && run.exchange_id.is_none() && !run.trigger.looks_back()
}

/// Whether something from outside started a run, or any before it in its chain. Then its owner says yes to every
/// command.
pub async fn came_from_outside(run: &Run) -> laravel::Result<bool> {
    // What a webhook sent is forgotten once its run ends, but not how much it was...
    let is_from_outside = |run: &Run| {
        run.trigger.is_unproven()
            || run.trigger == Trigger::Artifact
            || run.webhook_bytes.is_some()
            || run.github_event.is_some()
            || run.checked == Some(CheckResult::Found)
            || run.on_behalf.as_ref().is_some_and(|on_behalf| on_behalf.by_mail)
    };

    if is_from_outside(run) || run.chain.is_empty() {
        return Ok(is_from_outside(run));
    }

    Ok(Run::query()
        .filter(Run::chain.eq(run.chain.as_str()))
        .get()
        .await?
        .iter()
        .any(is_from_outside))
}

/// Whether its owner wants a say before each command, for each of their computers a nano has in a run, by name.
pub async fn whether_asked(nano: &Nano, run: &Run) -> laravel::Result<HashMap<String, bool>> {
    let computers = own_computers::for_run(nano, run).await?;
    let always = !computers.is_empty() && came_from_outside(run).await?;

    Ok(computers
        .into_iter()
        .map(|computer| (computer.name, computer.asks || always))
        .collect())
}

/// Said when a yes was for another computer than the one with that name now.
pub const ANOTHER_COMPUTER: &str =
    "That computer changed or is gone since you asked, so nothing was started. Ask again if it still fits.";

/// A computer as a card shows it, which is what a yes is for.
pub fn asked(computer: &OwnComputer) -> AskedComputer {
    AskedComputer {
        name: computer.name.clone(),
        system: computer.system.clone(),
        runs_as: computer.runs_as.clone(),
        key: computer.public_key.clone(),
    }
}

/// The computer that a call is for, as it is now.
pub async fn shown_on_card(nano: &Nano, person: Person, call: &Value) -> laravel::Result<Option<AskedComputer>> {
    let usable = own_computers::usable(nano, person).await?;

    Ok(call["computer"]
        .as_str()
        .and_then(|name| usable.iter().find(|computer| computer.name == name))
        .map(asked))
}

/// Why it's no use to ask anyone about a command for this computer now.
pub async fn why_not(nano: &Nano, person: Person, call: &Value) -> laravel::Result<Option<String>> {
    let usable = own_computers::usable(nano, person).await?;
    let computer = usable
        .iter()
        .find(|computer| Some(computer.name.as_str()) == call["computer"].as_str());

    Ok(match computer {
        Some(computer) if computer.paused => Some(PAUSED.to_owned()),
        Some(computer) if !own_computers::is_connected(computer).await => Some(not_connected(computer)),
        _ => None,
    })
}

const PAUSED: &str = "Your owner stopped everything on that computer, so nothing starts there until they let it. Don't \
    try again. Tell them that `nanocrew-link resume` there lets you go on.";

/// Save a command and send it. The computer has to be connected.
pub async fn start(
    nano: &Nano,
    run_id: Option<u64>,
    computer: &OwnComputer,
    command: &str,
    folder: Option<&str>,
) -> laravel::Result<OwnCommand> {
    let lines = laravel::resolve::<Lines>().await?;

    if !lines.is_open(computer.id) {
        return Err(offline(computer));
    }

    let run = match run_id {
        Some(id) => Run::find(id).await?,
        None => None,
    };
    let run = run
        .filter(can_run)
        .ok_or_else(|| laravel::abort_with(422, "You can't use your owner's computers here."))?;

    let saved = db::transaction(async |_tx| {
        // Whoever said stop a moment ago didn't see this one, so nothing would end it...
        if Run::find_or_fail(run.id).await?.stopping {
            return Err(laravel::abort_with(
                409,
                "This work was stopped, so nothing was started.",
            ));
        }

        let now = OwnComputer::find(computer.id)
            .await?
            .filter(|now| now.public_key == computer.public_key)
            .ok_or_else(|| laravel::abort_with(404, "Your owner disconnected that computer."))?;

        if now.paused {
            return Err(laravel::abort_with(409, PAUSED));
        }

        if running_on(computer.id).await? >= AT_ONCE {
            return Err(laravel::abort_with(
                409,
                format!("{AT_ONCE} commands run there already. Wait for one, or end one with stop_on_computer."),
            ));
        }

        create!(OwnCommand {
            user_id: run.user_id,
            own_computer_id: computer.id,
            nano_id: Some(nano.id),
            side_chat_id: run.room.in_side(),
            run_id: Some(run.id),
            chain: run.chain.as_str(),
            number: Uuid::new_v4().to_string(),
            command: command,
            folder: folder.map(str::to_owned),
            state: OwnCommandState::Sent,
            began_at: laravel::now().timestamp(),
        })
        .await
    })
    .await?;

    let is_sent = lines.say(
        computer.id,
        ToComputer::Start(Start {
            number: saved.number.clone(),
            command: command.to_owned(),
            folder: folder.map(str::to_owned),
            nano: nano.name.clone(),
        }),
    );

    if !is_sent {
        // It was never on its way...
        close(&saved, OwnCommandState::Never).await?;

        return Err(offline(computer));
    }

    Ok(saved)
}

fn offline(computer: &OwnComputer) -> laravel::Error {
    laravel::abort_with(409, not_connected(computer))
}

fn not_connected(computer: &OwnComputer) -> String {
    format!(
        "{} isn't connected now, so nothing was started there. It may be off or asleep. Tell your owner, and don't \
         use another computer instead unless they want that.",
        computer.name
    )
}

/// One of this nano's commands for this person.
pub async fn find(nano: &Nano, person: Person, computer: &OwnComputer, number: &str) -> laravel::Result<OwnCommand> {
    OwnCommand::query()
        .filter(OwnCommand::nano_id.eq(nano.id))
        .filter(OwnCommand::user_id.eq(person.id()))
        .filter(OwnCommand::own_computer_id.eq(computer.id))
        .filter(OwnCommand::number.eq(number.trim()))
        .first()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "You have no such command there."))
}

/// Wait until a command is over, but no longer than this. What it said is as new as the computer can tell.
pub async fn wait_for(command: OwnCommand, wait: Duration) -> laravel::Result<OwnCommand> {
    let command = until(command, Instant::now() + wait, |command| !command.state.is_open()).await?;

    if !command.state.is_open() {
        return Ok(command);
    }

    let lines = laravel::resolve::<Lines>().await?;
    let before = command.reports;
    let is_asked = lines.say(
        command.own_computer_id,
        ToComputer::Look {
            number: command.number.clone(),
        },
    );

    if !is_asked {
        return Ok(command);
    }

    until(command, Instant::now() + ANSWERS_WITHIN, |command| {
        command.reports > before
    })
    .await
}

/// End a command, and say how it is.
pub async fn stop(command: OwnCommand) -> laravel::Result<OwnCommand> {
    if !command.state.is_open() {
        return Ok(command);
    }

    mark(vec![command.id]).await?;
    end(&command).await?;

    until(command, Instant::now() + ANSWERS_WITHIN, |command| {
        !command.state.is_open()
    })
    .await
}

/// Look at a command again whenever something was heard, until it's as it should be or that takes too long.
async fn until(
    command: OwnCommand,
    deadline: Instant,
    is_enough: impl Fn(&OwnCommand) -> bool,
) -> laravel::Result<OwnCommand> {
    let mut news = laravel::resolve::<Lines>().await?.news();
    let id = command.id;

    loop {
        news.borrow_and_update();
        let now = OwnCommand::find(id)
            .await?
            .ok_or_else(|| laravel::abort_with(404, "Your owner disconnected that computer, so it ended there."))?;

        if is_enough(&now) || !matches!(timeout_at(deadline, news.changed()).await, Ok(Ok(()))) {
            return Ok(now);
        }
    }
}

pub async fn running_on(computer_id: u64) -> laravel::Result<u64> {
    open().filter(OwnCommand::own_computer_id.eq(computer_id)).count().await
}

/// What a computer has to hear once it's back: first what has to end, and then what we don't know the end of.
pub async fn left_open(computer_id: u64) -> laravel::Result<Vec<ToComputer>> {
    let mut left = open()
        .filter(OwnCommand::own_computer_id.eq(computer_id))
        .order_by(OwnCommand::id.asc())
        .get()
        .await?;
    left.sort_by_key(|command| !command.stopping);

    Ok(left
        .into_iter()
        .map(|OwnCommand { number, stopping, .. }| {
            if stopping {
                ToComputer::Stop { number }
            } else {
                ToComputer::Look { number }
            }
        })
        .collect())
}

/// A computer says how a command is.
pub async fn hear(computer: &OwnComputer, report: Report) -> laravel::Result<()> {
    db::transaction(async |_tx| {
        let found = open()
            .filter(OwnCommand::own_computer_id.eq(computer.id))
            .filter(OwnCommand::number.eq(report.number.as_str()))
            .first()
            .await?;
        // One that's over stays as it was...
        let Some(mut command) = found else { return Ok(()) };

        let (state, exit_code, why): (_, _, Option<String>) = match report.state {
            State::Running => (OwnCommandState::Running, None, None),
            State::Ended(code) => (OwnCommandState::Ended, Some(code), None),
            State::Stopped => (OwnCommandState::Stopped, None, None),
            State::CutOff => (OwnCommandState::CutOff, None, None),
            State::Lost => (OwnCommandState::Lost, None, None),
            State::Never => (OwnCommandState::Never, None, None),
            State::Paused => (OwnCommandState::Paused, None, None),
            State::Failed(why) => (OwnCommandState::Failed, None, Some(why.chars().take(1_000).collect())),
        };
        let now = laravel::now().timestamp();
        let reports = command.reports + 1;
        let output: String = report.output.chars().take(MOST_CHARS).collect();

        update!(command {
            state: state,
            exit_code: exit_code,
            why: why,
            output: output,
            reports: reports,
            ended_at: (!state.is_open()).then_some(now),
        })
        .await
    })
    .await
}

async fn close(command: &OwnCommand, state: OwnCommandState) -> laravel::Result<()> {
    open()
        .filter(OwnCommand::id.eq(command.id))
        .update()
        .state(state)
        .ended_at(Some(laravel::now().timestamp()))
        .await
        .map(|_| ())
}

/// This person said stop in one of the nano's chats. The commands still have to end, once that's saved.
pub async fn stopped(nano: &Nano, room: Room, person: Person, spared: Option<&str>) -> laravel::Result<Aftermath> {
    let mut commands = here(nano, room)
        .filter(OwnCommand::user_id.eq(person.id()))
        .get()
        .await?;
    commands.retain(|command| spared != Some(command.chain.as_str()));

    ending(commands).await
}

/// Everything in these chains was stopped.
pub async fn stopped_in(chains: &[String]) -> laravel::Result<Aftermath> {
    ending(open().filter(OwnCommand::chain.is_in(chains.to_vec())).get().await?).await
}

/// All that this nano runs, or that runs for this person, or both.
pub async fn stopped_all(nano: Option<&Nano>, person: Option<Person>) -> laravel::Result<Aftermath> {
    let mut commands = open();

    if let Some(nano) = nano {
        commands = commands.filter(OwnCommand::nano_id.eq(nano.id));
    }

    if let Some(person) = person {
        commands = commands.filter(OwnCommand::user_id.eq(person.id()));
    }

    ending(commands.get().await?).await
}

async fn ending(commands: Vec<OwnCommand>) -> laravel::Result<Aftermath> {
    mark(commands.iter().map(|command| command.id).collect()).await?;

    Ok(Aftermath::ending_elsewhere(commands))
}

/// Whether the computer is connected or not, these have to end.
async fn mark(ids: Vec<u64>) -> laravel::Result<()> {
    if ids.is_empty() {
        return Ok(());
    }

    open()
        .filter(OwnCommand::id.is_in(ids))
        .update()
        .stopping(true)
        .await
        .map(|_| ())
}

/// Tell the computer to end one. If it isn't connected, that's the first thing it hears when it's back.
pub async fn end(command: &OwnCommand) -> laravel::Result<()> {
    laravel::resolve::<Lines>().await?.say(
        command.own_computer_id,
        ToComputer::Stop {
            number: command.number.clone(),
        },
    );

    Ok(())
}

pub async fn has_any(nano: &Nano, room: Room, person: Person) -> laravel::Result<bool> {
    here(nano, room)
        .filter(OwnCommand::user_id.eq(person.id()))
        .filter(OwnCommand::stopping.eq(false))
        .exists()
        .await
}

/// What still runs for whoever looks at a nano's chat, so they can stop it there.
pub async fn shown(nano: &Nano, room: Room, viewer: Person) -> laravel::Result<Vec<Shown>> {
    let commands = here(nano, room)
        .filter(OwnCommand::user_id.eq(viewer.id()))
        .filter(OwnCommand::stopping.eq(false))
        .order_by(OwnCommand::id.asc())
        .get()
        .await?;
    let names: HashMap<u64, String> = OwnComputer::query()
        .filter(OwnComputer::user_id.eq(viewer.id()))
        .get()
        .await?
        .into_iter()
        .map(|computer| (computer.id, computer.name))
        .collect();

    Ok(commands
        .into_iter()
        .map(|command| Shown {
            key: format!("own-command-{}", command.id),
            what: command.command,
            computer: names.get(&command.own_computer_id).cloned(),
        })
        .collect())
}

pub async fn forget_old() -> laravel::Result<()> {
    OwnCommand::query()
        .filter(OwnCommand::began_at.lt(laravel::now().timestamp() - KEPT))
        .delete()
        .await
        .map(|_| ())
}

/// What everyone's commands in one of a nano's chats are part of.
pub async fn chains_in(nano: &Nano, room: Room) -> laravel::Result<Vec<String>> {
    here(nano, room).pluck(OwnCommand::chain).await
}

/// What a nano still runs from one of its chats.
fn here(nano: &Nano, room: Room) -> db::Builder<OwnCommand> {
    open()
        .filter(OwnCommand::nano_id.eq(nano.id))
        .filter(OwnCommand::side_chat_id.eq(room.in_side()))
}

fn open() -> db::Builder<OwnCommand> {
    OwnCommand::query().filter(OwnCommand::state.is_in(OwnCommandState::OPEN))
}
