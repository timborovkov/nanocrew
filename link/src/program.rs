//! What the program does while it runs: it keeps the line open, runs what comes through it, and ends that when its
//! owner says so or the line is gone for too long.

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;
use tokio::sync::mpsc;
use tokio::time::{Instant, MissedTickBehavior, interval, timeout};

use crate::Trouble;
use crate::address::Address;
use crate::commands::Commands;
use crate::connect::hello;
use crate::home::Home;
use crate::journal::Journal;
use crate::line::{self, Event};
use crate::protocol::{FromComputer, Keys, Report, Start, State, ToComputer, Why, hex};

/// How soon it notices `nanocrew-link stop`.
const LOOKS_EVERY: Duration = Duration::from_millis(500);
/// How long everything has to end before the program does.
const ENDS_WITHIN: Duration = Duration::from_secs(5);
/// A nano that goes on working isn't announced again.
const TELLS_EVERY: Duration = Duration::from_secs(10 * 60);

pub struct Settings {
    pub home: Home,
    /// This program.
    pub program: PathBuf,
    /// Where commands start.
    pub starts_in: PathBuf,
    pub alone_for: Duration,
    /// Whether to show a notification when a nano starts working here.
    pub notifies: bool,
}

/// Work until Nanocrew says that it's over, and return why.
pub async fn run(settings: Settings) -> Result<Why, Trouble> {
    let Settings {
        home,
        program,
        starts_in,
        alone_for,
        notifies,
    } = settings;
    let config = home
        .config()?
        .ok_or_else(|| Trouble::new("This computer isn't connected to a Nanocrew."))?;
    let mut commands = Commands::new(program, starts_in, Journal::open(&home.log())?);
    let mut notices = notifies.then(HashMap::new);
    let (say, to_say) = mpsc::unbounded_channel();
    let (tell, mut events) = mpsc::unbounded_channel();
    // Any new key is as good as random...
    let session = hex(&Keys::new()?.private[..8]);
    let mut paused = home.is_paused();
    let line = tokio::spawn(line::keep(
        Address::read(&config.address)?,
        config.keys()?,
        config.server_key()?,
        hello(session, paused),
        home.clone(),
        tell,
        to_say,
    ));
    let mut is_up = None;
    // A clock that stands still while the computer sleeps...
    let mut heard_at = Instant::now();
    let mut looks = interval(LOOKS_EVERY);
    looks.set_missed_tick_behavior(MissedTickBehavior::Delay);

    let why = loop {
        tokio::select! {
            event = events.recv() => match event {
                Some(Event::Up) => {
                    heard_at = Instant::now();
                    is_up = Some(true);
                    println!("Connected to {} as {}.", config.address, config.name);
                    // It may have changed since the line was opened...
                    let _ = say.send(FromComputer::Paused { paused: home.is_paused() });
                }
                Some(Event::Down(trouble)) => {
                    if is_up != Some(false) {
                        println!("{trouble}\nTrying again until it works.");
                    }

                    is_up = Some(false);
                }
                Some(Event::Said(message)) => {
                    heard_at = Instant::now();

                    match message {
                        ToComputer::Start(start) => {
                            let report = begin(&mut commands, &home, &start);

                            if report.state == State::Running {
                                notify(notices.as_mut(), &start);
                            }

                            let _ = say.send(FromComputer::Report(report));
                        }
                        ToComputer::Look { number } => {
                            let _ = say.send(FromComputer::Report(commands.look(&number)));
                        }
                        ToComputer::Stop { number } => {
                            commands.stop(&number, State::Stopped);
                            let report = commands.look(&number);

                            // One that runs answers once it's over...
                            if report.state != State::Running {
                                let _ = say.send(FromComputer::Report(report));
                            }
                        }
                        ToComputer::Goodbye { why: why @ (Why::Disconnected | Why::Replaced) } => break why,
                        ToComputer::Goodbye { why: Why::Other }
                        | ToComputer::Welcome { .. }
                        | ToComputer::Ping
                        | ToComputer::Unknown => {}
                    }
                }
                None => return Err(Trouble::new("The program lost its line for good. Start it again.")),
            },
            report = commands.next() => {
                let _ = say.send(FromComputer::Report(report));
            }
            _ = looks.tick() => {
                if home.is_paused() != paused {
                    paused = !paused;
                    let _ = say.send(FromComputer::Paused { paused });
                }

                if paused {
                    commands.stop_all(&State::Stopped);
                } else if heard_at.elapsed() > alone_for {
                    commands.stop_all(&State::CutOff);
                }
            }
        }
    };

    line.abort();
    commands.stop_all(&State::Stopped);
    let _ = timeout(ENDS_WITHIN, async {
        while commands.is_any() {
            commands.next().await;
        }
    })
    .await;

    if why == Why::Disconnected {
        home.forget()?;
    }

    Ok(why)
}

fn begin(commands: &mut Commands, home: &Home, start: &Start) -> Report {
    if home.is_paused() {
        return Report {
            number: start.number.clone(),
            state: State::Paused,
            output: String::new(),
        };
    }

    commands.start(start)
}

/// Say on the screen that a nano works here. Where that can't be shown, the log still has it.
fn notify(notices: Option<&mut HashMap<String, Instant>>, start: &Start) {
    let Some(notices) = notices else { return };
    let now = Instant::now();

    if notices
        .insert(start.nano.clone(), now)
        .is_some_and(|before| now - before < TELLS_EVERY)
    {
        return;
    }

    let text = format!(
        "{} is working on this computer. To end that, run: nanocrew-link stop",
        start.nano
    );
    let mut command = if cfg!(target_os = "macos") {
        let mut command = Command::new("/usr/bin/osascript");
        command.args([
            "-e",
            "on run argv",
            "-e",
            "display notification (item 1 of argv) with title \"Nanocrew\"",
            "-e",
            "end run",
            "--",
        ]);
        command
    } else {
        let mut command = Command::new("notify-send");
        command.args(["--", "Nanocrew"]);
        command
    };
    command
        .arg(text)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    tokio::spawn(async move { command.status().await });
}
