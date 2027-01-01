//! Each nano's computer: a Docker container it runs commands in, keeps files in and browses with.
//!
//! The nano controls its files and what it runs, and with an image that doesn't keep its browser apart,
//! even the programs our own scripts use there. So whatever comes out is untrusted, always limited in
//! size, and never decides anything out here.

mod bring;
mod browser;
mod carrying;
mod daytona;
mod desktop;
mod docker;
mod e2b;
mod fake;
mod files;
mod from_page;
mod hands;
mod hiding;
mod lines;
mod paying;
mod places;
mod pointing;
mod printing;
mod railway;
mod recording;
mod registry;
mod remote;
mod screen;
mod signing_in;
mod starting;
mod tailnet;
mod terminal;
mod workspaces;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};
use std::time::Duration;

use laravel::config::Section;
use laravel::container::singleton;
use laravel::http::client::Client;
use laravel::model::create;
use laravel::prelude::Inject;
use laravel::time::Timestamp;
use serde::Serialize;
use tokio::sync::{OwnedMutexGuard, watch};
use tokio::time::{Instant, sleep, timeout};

pub use bring::Bringing;
pub use browser::{Act, BROWSER_MARK, Browser, Filling, OpenPage, Page, PageMark, Tab, Target, UNTRUSTED};
pub use carrying::{Download, Downloads};
pub use desktop::{Desk, Desktop};
pub use docker::UNAVAILABLE;
pub use files::{Entry, FileStream, Folder, Kind, MAX_WRITE_BYTES, plain_path};
pub use from_page::FromPage;
pub use hands::{Action, Button, Chord, DESKTOP, SUBAGENTS_DESKTOP};
pub use hiding::HIDDEN_CARD;
pub use lines::LineInput;
pub use paying::{CardDetails, CardField, CardPart, Checkout, Paid};
pub use places::{Build, Key};
pub use pointing::{Gesture, Keys, Sight, Spot, View, Window};
pub use recording::Clip;
pub use remote::quote;
pub use screen::{Screen, ScreenOf};
pub use signing_in::{Secret, SecretFilling};
pub use starting::Stage;
pub use tailnet::{Joined, NotJoined, Tailnet};
pub use terminal::{Said, Size, Terminal, TerminalInput};
pub use workspaces::{NotPacked, Unavailable, Unread, Workspaces};

use crate::config::services::SandboxConfig;
use crate::models::{Computer, Place};
use docker::{Docker, unavailable};
use fake::Fake;
use places::Places;
use starting::{Start, Starts};
use tokio::sync::broadcast::Receiver;

/// A new machine has to start and download the image.
const TRIAL_LIMIT: Duration = Duration::from_mins(4);
/// How long stopping waits for a computer, so it never hangs.
const STOP_LIMIT: Duration = Duration::from_secs(10);
/// What a command says that ended because its computer did.
const CUT_OFF: &str = "[The whole computer was stopped while this ran, for another reason. This may be only part of \
                       what it said and did.]";

/// Runs each nano's computer.
pub struct Sandbox {
    config: SandboxConfig,
    places: RwLock<Places>,
    /// Whether computers are written down in the database, so they can always be found again.
    recorded: bool,
    changing: tokio::sync::Mutex<()>,
    /// The old computers whose files are being brought over.
    bringing: bring::InHand,
    /// How many times computers went somewhere else, so a start can tell that it's too late.
    moves: watch::Sender<u64>,
    /// While this is set, no computer starts.
    closed: AtomicBool,
    /// The computers `try_out` is using right now.
    trials: Mutex<HashSet<String>>,
    lifecycles: Mutex<HashMap<String, Arc<tokio::sync::Mutex<Lifecycle>>>>,
    starts: Starts,
    /// What's under way on each computer: commands, steps with files or the browser, and someone in control.
    running: Mutex<HashMap<String, UnderWay>>,
    /// Locked while a nano or a subagent of it changes a file there.
    edits: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// The hosts each nano's browser may not reach.
    blocked: Mutex<HashMap<String, Vec<String>>>,
    /// The numbers of payment cards that no browser may repeat, for each computer.
    hidden: Mutex<HashMap<String, Vec<String>>>,
    /// The computers whose browsers have downloads for us.
    downloaded: Mutex<HashSet<String>>,
    /// What nanos record of their screens.
    recordings: Mutex<HashMap<String, recording::Recording>>,
    /// Locked while a recording starts or ends.
    recorders: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// The subagents that may have a screen open, with their computer. Whatever cuts off all of these, such as a
    /// restart, also stops the computers.
    subagents_screens: Mutex<HashSet<(String, u64)>>,
}

/// What a command gets besides itself.
#[derive(Clone, Copy, Debug, Default)]
pub struct With<'a> {
    /// A token that signs `git` and `gh` in to GitHub.
    pub github: Option<&'a str>,
    /// Whose desktop its windows show on, if they should. It opens for that.
    pub on_desktop: Option<Desk>,
}

/// How computers work in one place.
enum Mode {
    Docker(Arc<Docker>),
    Fake(Box<Fake>),
}

/// Locked while a container starts or goes away, so two requests never do both at once.
#[derive(Default)]
struct Lifecycle {
    /// The nano was deleted. Anything still in flight for it mustn't bring its computer back.
    retired: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CommandOutput {
    /// The exit status, or `None` when the command had to be stopped, or goes on.
    pub exit_code: Option<i32>,
    pub output: String,
    pub truncated: bool,
    /// What it's called while it goes on in the background.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub running: Option<String>,
}

/// How long to wait before looking at a command again, a little longer each time.
const LOOKS_AGAIN_AFTER: [u64; 5] = [1, 2, 3, 5, 10];

/// How a run's commands end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Halt {
    /// The run is over. A command of it that was still on its way doesn't start any more either.
    ForGood,
    /// It goes on later.
    ForNow,
}

#[derive(Default)]
struct UnderWay {
    count: usize,
    /// How often the whole computer was stopped since the first of these began.
    stops: usize,
}

/// Counts a command or a step for as long as it runs, or a screen for as long as someone uses it.
#[must_use]
pub struct Running<'a> {
    all: &'a Mutex<HashMap<String, UnderWay>>,
    name: String,
    stops_before: usize,
}

impl<'a> Running<'a> {
    fn start(all: &'a Mutex<HashMap<String, UnderWay>>, name: &str) -> Self {
        let mut running = lock(all);
        let here = running.entry(name.to_owned()).or_default();
        here.count += 1;

        Self {
            all,
            name: name.to_owned(),
            stops_before: here.stops,
        }
    }

    /// Whether the whole computer was stopped meanwhile.
    fn was_cut_off(&self) -> bool {
        lock(self.all)
            .get(&self.name)
            .is_some_and(|here| here.stops > self.stops_before)
    }
}

/// A computer that something else uses already.
struct InUse<'a> {
    all: &'a Mutex<HashMap<String, UnderWay>>,
    name: &'a str,
}

impl InUse<'_> {
    /// Let whatever is under way know that the computer is about to stop. Call it before, or a command
    /// could end first.
    fn cut_off(&self) {
        if let Some(here) = lock(self.all).get_mut(self.name) {
            here.stops += 1;
        }
    }
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        let mut all = lock(self.all);

        if let Some(here) = all.get_mut(&self.name) {
            here.count -= 1;

            if here.count == 0 {
                all.remove(&self.name);
            }
        }
    }
}

/// Keeps computers from starting, while where they are changes.
pub struct Closed<'a>(&'a Sandbox);

impl Drop for Closed<'_> {
    fn drop(&mut self) {
        self.0.closed.store(false, Ordering::SeqCst);
    }
}

/// Listed while a test uses its computer, also when whoever asked for it is gone before the end.
struct Trial<'a> {
    all: &'a Mutex<HashSet<String>>,
    name: String,
}

impl<'a> Trial<'a> {
    fn start(all: &'a Mutex<HashSet<String>>, name: &str) -> Self {
        lock(all).insert(name.to_owned());

        Self {
            all,
            name: name.to_owned(),
        }
    }
}

impl Drop for Trial<'_> {
    fn drop(&mut self) {
        lock(self.all).remove(&self.name);
    }
}

fn no_command() -> laravel::Error {
    laravel::abort_with(
        404,
        "There's no such command any more. Only the newest are kept, and only as long as the computer is.",
    )
}

fn moved() -> laravel::Error {
    laravel::abort_with(409, "This nano's computer just moved. Try again.")
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Mode {
    async fn check(&self) -> laravel::Result<()> {
        match self {
            Self::Docker(docker) => docker.check().await,
            Self::Fake(fake) => fake.check(),
        }
    }

    async fn start(&self, name: &str, start: &Start<'_>, in_use: Option<&InUse<'_>>) -> laravel::Result<()> {
        match self {
            Self::Docker(docker) => docker.ensure_running(name, start, in_use).await,
            Self::Fake(fake) => fake.start(start).await,
        }
    }

    async fn run(
        &self,
        name: &str,
        command: &str,
        run_id: Option<u64>,
        wait: Option<Duration>,
        github: Option<&str>,
        options: &[&str],
    ) -> laravel::Result<CommandOutput> {
        match self {
            Self::Docker(docker) => docker.execute(name, command, run_id, wait, github, options).await,
            Self::Fake(fake) => fake.run(command, github).await,
        }
    }

    async fn look_at_command(&self, name: &str, id: &str) -> laravel::Result<Option<CommandOutput>> {
        match self {
            Self::Docker(docker) => docker.look_at_command(name, id).await,
            Self::Fake(fake) => Ok(fake.look_at_command(id)),
        }
    }

    async fn stop_command(&self, name: &str, id: &str) -> laravel::Result<()> {
        match self {
            Self::Docker(docker) => docker.stop_command(name, id).await?,
            Self::Fake(fake) => fake.stop_command(),
        }

        Ok(())
    }

    async fn interrupt_run(&self, name: &str, run_id: u64, halt: Halt) -> laravel::Result<()> {
        match self {
            Self::Docker(docker) => docker.kill_run(name, run_id, halt).await?,
            Self::Fake(fake) => fake.interrupt_run(run_id, halt)?,
        }

        Ok(())
    }

    async fn interrupt(&self, name: &str) -> laravel::Result<()> {
        match self {
            Self::Docker(docker) => docker.kill(name).await?,
            Self::Fake(fake) => fake.interrupt(),
        }

        Ok(())
    }

    async fn remove(&self, name: &str) -> laravel::Result<()> {
        match self {
            Self::Docker(docker) => docker.remove(name).await,
            Self::Fake(fake) => fake.destroy().await,
        }
    }
}

impl Sandbox {
    /// A sandbox with Docker on this machine. Other places need a [`Key`].
    pub fn docker(config: SandboxConfig) -> Self {
        let places = Places::local(config.clone());

        Self::new(config, places, false)
    }

    /// Write computers down in the database from now on.
    #[must_use]
    pub fn recorded(mut self) -> Self {
        self.recorded = true;
        self
    }

    /// A sandbox that records commands instead of running them, and keeps files in memory.
    pub fn fake() -> Self {
        Self::new_fake(Fake::default)
    }

    /// A sandbox whose commands run until they're stopped.
    pub fn fake_that_never_finishes() -> Self {
        Self::new_fake(Fake::endless)
    }

    /// The same without a network, so without a browser too.
    pub fn fake_offline_that_never_finishes() -> Self {
        Self::new_fake(Fake::endless_offline)
    }

    /// A fake sandbox with a web browser that shows the same page whatever it's asked.
    pub fn fake_with_browser() -> Self {
        Self::new_fake(Fake::with_browser)
    }

    /// One whose browser is on a screen that never stops changing.
    pub fn fake_with_screen() -> Self {
        let sandbox = Self::fake_with_browser();
        sandbox.add_screen();

        sandbox
    }

    fn new_fake(new: impl Fn() -> Fake) -> Self {
        let config = SandboxConfig {
            image: String::new(),
            network: "none".to_owned(),
            memory: String::new(),
            cpus: String::new(),
            processes: 256,
            command_timeout: 60,
        };

        Self::new(config, Places::fake(new), true)
    }

    fn new(config: SandboxConfig, places: Places, recorded: bool) -> Self {
        Self {
            config,
            places: RwLock::new(places),
            recorded,
            changing: tokio::sync::Mutex::default(),
            bringing: Arc::default(),
            moves: watch::Sender::default(),
            closed: AtomicBool::default(),
            trials: Mutex::default(),
            lifecycles: Mutex::default(),
            starts: Starts::default(),
            running: Mutex::default(),
            edits: Mutex::default(),
            blocked: Mutex::default(),
            hidden: Mutex::default(),
            downloaded: Mutex::default(),
            recordings: Mutex::default(),
            recorders: Mutex::default(),
            subagents_screens: Mutex::default(),
        }
    }

    pub async fn run(&self, name: &str, command: &str) -> laravel::Result<CommandOutput> {
        self.run_for(name, command, None, None).await
    }

    /// `run`, as part of a run, so `interrupt_run` can end it. After `wait`, or as long as the settings say, it
    /// goes on in the background.
    pub async fn run_for(
        &self,
        name: &str,
        command: &str,
        run_id: Option<u64>,
        wait: Option<Duration>,
    ) -> laravel::Result<CommandOutput> {
        self.run_with(name, command, run_id, wait, With::default()).await
    }

    /// `run_for`, with more that's for this command alone.
    pub async fn run_with(
        &self,
        name: &str,
        command: &str,
        run_id: Option<u64>,
        wait: Option<Duration>,
        with: With<'_>,
    ) -> laravel::Result<CommandOutput> {
        // Before it starts, so whoever turns the computer on for something else knows...
        let running = Running::start(&self.running, name);
        let mode = self.turn_on(name).await?;
        let settings = match with.on_desktop {
            Some(desk) => {
                self.note_desktop(name, desk);
                mode.open_desktop_for(name, desk).await?
            }
            None => Vec::new(),
        };
        let options = desktop::as_options(&settings);
        let mut done = mode.run(name, command, run_id, wait, with.github, &options).await?;

        // Otherwise it looks as if the command had failed by itself...
        if done.exit_code != Some(0) && running.was_cut_off() {
            done.exit_code = None;
            done.output = format!("{}\n{CUT_OFF}", done.output.trim_end()).trim_start().to_owned();
        }

        Ok(done)
    }

    /// How far a command in the background is, once it's over or `wait` has passed.
    pub async fn wait_for_command(&self, name: &str, id: &str, wait: Duration) -> laravel::Result<CommandOutput> {
        // An ID becomes part of a path...
        if id.len() != docker::COMMAND_ID_LENGTH || !id.bytes().all(|byte| byte.is_ascii_alphanumeric()) {
            return Err(no_command());
        }

        let _running = Running::start(&self.running, name);
        let mode = self.turn_on(name).await?;
        let until = Instant::now() + wait;
        let mut pauses = LOOKS_AGAIN_AFTER.into_iter();
        let mut pause = 1;

        loop {
            let seen = mode.look_at_command(name, id).await?.ok_or_else(no_command)?;
            let left = until.saturating_duration_since(Instant::now());

            if seen.running.is_none() || left.is_zero() {
                return Ok(seen);
            }

            pause = pauses.next().unwrap_or(pause);
            sleep(left.min(Duration::from_secs(pause))).await;
        }
    }

    /// End a command in the background, and return what it said last.
    pub async fn stop_command(&self, name: &str, id: &str) -> laravel::Result<CommandOutput> {
        // Whether there is one comes first...
        let seen = self.wait_for_command(name, id, Duration::ZERO).await?;

        if seen.running.is_none() {
            return Ok(seen);
        }

        self.here()?.stop_command(name, id).await?;

        self.wait_for_command(name, id, Duration::ZERO).await
    }

    /// Keep a computer that's on from being replaced because of its image or another setting, for as long
    /// as the result is held. A different network still replaces it, so one that's turned off is off.
    /// Someone who only watches doesn't hold this.
    pub fn keep_as_it_is(&self, name: &str) -> Running<'_> {
        Running::start(&self.running, name)
    }

    /// End what one run started on the computer, and leave the rest alone. That's also what went on in the
    /// background, but not a program that outlived its command and dropped what marks it.
    pub async fn interrupt_run(&self, name: &str, run_id: u64, halt: Halt) -> laravel::Result<()> {
        self.here()?.interrupt_run(name, run_id, halt).await
    }

    /// Turn the computer on. What a nano does turns it on by itself, but looking at it never does.
    pub async fn start(&self, name: &str) -> laravel::Result<()> {
        self.keep_on(name).await.map(drop)
    }

    /// `start`, and keep it as it is for as long as the result is held.
    pub async fn keep_on(&self, name: &str) -> laravel::Result<Running<'_>> {
        let running = Running::start(&self.running, name);
        self.turn_on(name).await?;

        Ok(running)
    }

    /// The caller is counted in `running` already, and holds that for as long as it uses the computer.
    async fn turn_on(&self, name: &str) -> laravel::Result<Arc<Mode>> {
        let lifecycle = self.lifecycle(name);
        let lifecycle = lifecycle.lock().await;

        if lifecycle.retired {
            return Err(laravel::abort_with(410, "This computer was deleted."));
        }

        let moves = *self.moves.borrow();
        let place = self.place();
        let mode = self.at(place)?;

        let is_shared = lock(&self.running).get(name).is_some_and(|here| here.count > 1);
        let in_use = is_shared.then(|| self.in_use(name));

        self.start_recorded(&mode, place, name, Some(moves), in_use.as_ref())
            .await?;

        // Starting takes a moment, and computers may be somewhere else by now...
        if *self.moves.borrow() != moves {
            mode.interrupt(name).await?;
            return Err(moved());
        }

        Ok(mode)
    }

    /// Get what new computers need where nanos have them now, before one waits for it. This can take minutes,
    /// and starts no computer. Without `with_disks`, new machines at Railway download the image themselves.
    pub async fn prepare(&self, with_disks: bool) {
        if let Ok(mode) = self.here()
            && let Mode::Docker(docker) = &*mode
        {
            docker.prepare(with_disks).await;
        }
    }

    fn in_use<'a>(&'a self, name: &'a str) -> InUse<'a> {
        InUse {
            all: &self.running,
            name,
        }
    }

    /// What a computer that's starting is doing. Nothing while it's on or off.
    pub fn starting(&self, name: &str) -> Option<Stage> {
        self.starts.stage(name)
    }

    /// The names of computers whose `starting` changes, as it does.
    pub fn starts(&self) -> Receiver<String> {
        self.starts.subscribe()
    }

    pub async fn is_running(&self, name: &str) -> laravel::Result<bool> {
        match &*self.here()? {
            Mode::Docker(docker) => docker.for_looking().is_running(name).await,
            Mode::Fake(fake) => {
                fake.answer().await;
                Ok(fake.is_running())
            }
        }
    }

    /// End everything still running in the container. Files stay, and the next command starts it.
    ///
    /// Dropping `run` only disconnects from the command, which carries on inside the container.
    pub async fn interrupt(&self, name: &str) -> laravel::Result<()> {
        self.interrupt_at(self.place(), name).await
    }

    /// Remove the container and everything in its workspace. The next use starts an empty one. One
    /// that's left in another place stays there.
    pub async fn destroy(&self, name: &str) -> laravel::Result<()> {
        self.remove_from(self.place(), name).await
    }

    /// `destroy`, for a nano that's going away too, wherever it has a computer. Nothing can start one
    /// after this. What couldn't be removed is still written down.
    pub async fn retire(&self, name: &str) -> laravel::Result<()> {
        let lifecycle = self.lifecycle(name);
        let mut lifecycle = lifecycle.lock().await;
        lifecycle.retired = true;

        let mut places = HashSet::from([self.place()]);

        if self.recorded {
            let made = Computer::query().filter(Computer::sandbox.eq(name)).get().await?;
            places.extend(made.into_iter().map(|computer| computer.place));
        }

        let mut result = Ok(());

        for place in places {
            result = self.remove(place, name).await.and(result);
        }

        result
    }

    /// Undo `retire`, for a nano that couldn't be deleted after all. Its files are gone.
    pub async fn unretire(&self, name: &str) {
        self.lifecycle(name).lock().await.retired = false;
    }

    async fn remove(&self, place: Place, name: &str) -> laravel::Result<()> {
        self.at(place)?.remove(name).await?;
        self.cross_out(place, name).await
    }

    async fn cross_out(&self, place: Place, name: &str) -> laravel::Result<()> {
        if self.recorded {
            Computer::query()
                .filter(Computer::sandbox.eq(name))
                .filter(Computer::place.eq(place))
                .delete()
                .await?;
        }

        Ok(())
    }

    /// Start a computer. It's written down before it's made, so it can be removed whatever happens
    /// next. The caller holds its lifecycle, and says how many `moves` there were when it took `mode`,
    /// unless it wants this place whatever happens. One that's on and `in_use` stays as it
    /// is, unless its network changed.
    async fn start_recorded(
        &self,
        mode: &Mode,
        place: Place,
        name: &str,
        moves: Option<u64>,
        in_use: Option<&InUse<'_>>,
    ) -> laravel::Result<()> {
        let is_new = self.recorded && self.write_down(place, name).await?;

        // Whoever closed it counts the computers after that, so either they see this one or this sees them...
        let refusal = if self.closed.load(Ordering::SeqCst) {
            Some(laravel::abort_with(
                409,
                "Computers are being moved. Try again in a moment.",
            ))
        } else if moves.is_some_and(|moves| *self.moves.borrow() != moves) {
            // All of that can be over by now, and `mode` may be for an account that was left...
            Some(moved())
        } else {
            None
        };

        if let Some(refusal) = refusal {
            if is_new {
                self.cross_out(place, name).await?;
            }

            return Err(refusal);
        }

        let start = self.starts.begin(name);
        let started = mode.start(name, &start, in_use).await;

        if started.is_ok() && start.was_off() && self.recorded {
            self.go_back_to_tailnet(mode, place, name).await?;
        }

        // Without Docker nothing was made, and nothing could ever remove it...
        if is_new && started.as_ref().is_err_and(docker::is_not_installed) {
            self.cross_out(place, name).await?;
        }

        started
    }

    /// Returns whether it wasn't written down before.
    async fn write_down(&self, place: Place, name: &str) -> laravel::Result<bool> {
        if self.is_written_down(place, name).await? {
            return Ok(false);
        }

        let this = Computer::sandbox.eq(name) & Computer::place.eq(place);
        Computer::first_or_create(this, create!(Computer { .. })).await?;

        Ok(true)
    }

    async fn is_written_down(&self, place: Place, name: &str) -> laravel::Result<bool> {
        let this = Computer::sandbox.eq(name) & Computer::place.eq(place);

        Computer::query().filter(this).exists().await
    }

    /// Hold off other changes to files on a computer, so none is lost between reading a file and saving it. Goes
    /// for all of them, because one file can have many paths. Commands don't wait for it.
    pub async fn hold_edits(&self, name: &str) -> tokio::sync::OwnedMutexGuard<()> {
        let edits = Arc::clone(
            self.edits
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .entry(name.to_owned())
                .or_default(),
        );

        edits.lock_owned().await
    }

    fn lifecycle(&self, name: &str) -> Arc<tokio::sync::Mutex<Lifecycle>> {
        let mut lifecycles = self.lifecycles.lock().unwrap_or_else(PoisonError::into_inner);

        Arc::clone(lifecycles.entry(name.to_owned()).or_default())
    }

    fn at(&self, place: Place) -> laravel::Result<Arc<Mode>> {
        let places = self.places.read().unwrap_or_else(PoisonError::into_inner);

        places.at(place).map_err(unavailable)
    }

    /// How computers work where nanos have them now.
    fn here(&self) -> laravel::Result<Arc<Mode>> {
        self.at(self.place())
    }
}

/// Where computers are. `actions::places` decides, and keeps the database in step.
impl Sandbox {
    pub fn place(&self) -> Place {
        self.places.read().unwrap_or_else(PoisonError::into_inner).chosen
    }

    /// Hold this while the chosen place or a key changes.
    pub async fn changing(&self) -> tokio::sync::MutexGuard<'_, ()> {
        self.changing.lock().await
    }

    /// Use this place from now on. The caller keeps every nano from working meanwhile.
    pub fn choose(&self, place: Place) {
        self.change_places(|places| places.chosen = place);
        self.moves.send_modify(|moves| *moves += 1);
    }

    /// Changes whenever nanos' computers are somewhere else than before.
    pub fn moves(&self) -> watch::Receiver<u64> {
        self.moves.subscribe()
    }

    /// Keep computers from starting until this is dropped. One that's starting already is written down.
    /// The caller holds `changing`.
    pub fn close(&self) -> Closed<'_> {
        self.closed.store(true, Ordering::SeqCst);

        Closed(self)
    }

    pub fn connect(&self, key: Key, client: Client) {
        if !self.is_fake() {
            let place = key.place;
            let mode = key.open(self.config.clone(), client);

            self.change_places(|places| places.set(place, Ok(mode)));
        }
    }

    pub fn disconnect(&self, place: Place) {
        if !self.is_fake() {
            self.change_places(|places| places.close(place));
        }
    }

    /// Remember why a place can't be reached, to say so whenever someone tries.
    pub fn block(&self, place: Place, reason: &str) {
        self.change_places(|places| places.set(place, Err(reason.to_owned())));
    }

    fn change_places(&self, change: impl FnOnce(&mut Places)) {
        change(&mut self.places.write().unwrap_or_else(PoisonError::into_inner));
    }

    /// Why a place can't be used, if that's known without asking it.
    pub fn problem(&self, place: Place) -> Option<String> {
        self.places
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .at(place)
            .err()
    }

    /// Whether a place answers. Starts nothing there.
    pub async fn check(&self, place: Place) -> laravel::Result<()> {
        self.at(place)?.check().await
    }

    /// Start a small computer in a place, run a command on it and remove it again.
    pub async fn try_out(&self, place: Place) -> laravel::Result<()> {
        let name = format!("{}{}", Computer::TRIAL, laravel::str::uuid7());
        let _trial = Trial::start(&self.trials, &name);
        let lifecycle = self.lifecycle(&name);
        // Held all along, so nothing takes it for a forgotten one and removes it early...
        let _lifecycle = lifecycle.lock().await;
        let mode = self.at(place)?;

        // A place that doesn't answer couldn't remove it again either...
        mode.check().await?;

        let trial = async {
            self.start_recorded(&mode, place, &name, None, None).await?;
            mode.run(&name, "echo ready", None, None, None, &[]).await
        };
        let tried = match timeout(TRIAL_LIMIT, trial).await {
            Ok(Ok(output)) if output.exit_code == Some(0) => Ok(()),
            Ok(Ok(_)) => Err(unavailable("it started, but couldn't run a command")),
            Ok(Err(error)) => Err(error),
            Err(_) => Err(unavailable("it took too long to start")),
        };
        // Its place may have another account's key by now, which wouldn't find it...
        let removed = match mode.remove(&name).await {
            Ok(()) => self.cross_out(place, &name).await,
            Err(error) => Err(error),
        };

        self.lifecycles
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&name);

        if let Err(error) = &removed
            && self.recorded
            && !self.is_written_down(place, &name).await?
        {
            tracing::warn!(name, %error, "couldn't remove a test computer, and its key is gone");
            return Err(unavailable(format!(
                "the test computer couldn't be removed, and its key is gone. Delete {name} at {} yourself",
                place.label()
            )));
        }

        tried?;
        removed.map_err(|error| {
            tracing::warn!(%error, "couldn't remove a test computer, will try again");
            unavailable("it works, but the test computer couldn't be removed yet. Nanocrew will keep trying.")
        })
    }

    pub fn is_trying_out(&self, name: &str) -> bool {
        lock(&self.trials).contains(name)
    }

    /// `interrupt`, for a computer in one place.
    pub async fn interrupt_at(&self, place: Place, name: &str) -> laravel::Result<()> {
        // Nothing may start it before it's known to have stopped. But whoever holds this could take
        // long, and Stop shouldn't...
        let lifecycle = self.lifecycle(name);
        let _held = timeout(STOP_LIMIT, lifecycle.lock()).await;
        self.in_use(name).cut_off();

        self.at(place)?.interrupt(name).await
    }

    /// Remove a computer from one place, with its files.
    pub async fn remove_from(&self, place: Place, name: &str) -> laravel::Result<()> {
        let lifecycle = self.lifecycle(name);
        let _lifecycle = lifecycle.lock().await;

        self.remove(place, name).await
    }

    /// Forget which computers are in a place, because they can't be reached any more.
    pub async fn forget_all(&self, place: Place) -> laravel::Result<()> {
        Computer::query().filter(Computer::place.eq(place)).delete().await?;

        if self.place() == place {
            self.moves.send_modify(|moves| *moves += 1);
        }

        Ok(())
    }
}

/// For tests, about the fake where nanos have their computers now.
impl Sandbox {
    fn is_fake(&self) -> bool {
        self.with_fake(|_| ()).is_some()
    }

    fn with_fake<T>(&self, ask: impl FnOnce(&Fake) -> T) -> Option<T> {
        match &*self.here().ok()? {
            Mode::Docker(_) => None,
            Mode::Fake(fake) => Some(ask(fake)),
        }
    }

    /// Change what the fake browser has open.
    pub fn show_page(&self, page: Page) {
        self.with_fake(|fake| fake.show_page(page));
    }

    /// What the fake browser typed of someone's logins.
    pub fn typed_secrets(&self) -> Vec<(Secret, String)> {
        self.with_fake(Fake::secrets).unwrap_or_default()
    }

    /// The number and the security code of each card the fake browser typed.
    pub fn typed_cards(&self) -> Vec<(String, Option<String>)> {
        self.with_fake(Fake::cards).unwrap_or_default()
    }

    pub fn show_after_paying(&self, page: Page) {
        self.with_fake(|fake| fake.show_after_paying(page));
    }

    /// From now on nobody hears how a payment went.
    pub fn lose_payments(&self) {
        self.with_fake(Fake::lose_payments);
    }

    /// Leave something in the fake browser's folder for downloads.
    pub fn add_download(&self, name: &str, bytes: &[u8]) {
        self.with_fake(|fake| fake.add_download(name, bytes));
    }

    /// Which screen of a fake computer is being recorded.
    pub fn recorded_screen(&self) -> Option<ScreenOf> {
        self.with_fake(Fake::recording).flatten()
    }

    /// The token for GitHub that each command on a fake computer got.
    pub fn github_tokens(&self) -> Vec<Option<String>> {
        self.with_fake(Fake::github_tokens).unwrap_or_default()
    }

    /// What the fake browser got to upload.
    pub fn lent(&self) -> Vec<(String, Vec<u8>)> {
        self.with_fake(Fake::lent).unwrap_or_default()
    }

    /// Make a fake computer one with an older image, whose commands can get to its browser.
    pub fn expose_browser(&self) {
        self.with_fake(Fake::expose_browser);
    }

    /// Make it look like a fake computer moved to an image that keeps its browser apart.
    pub fn move_browser(&self, at: Timestamp) {
        self.with_fake(|fake| fake.move_browser(at));
    }

    /// Give the fake a screen, which `typed` belongs to.
    pub fn add_screen(&self) {
        self.with_fake(Fake::add_screen);
    }

    /// Make the fake never say whether a computer is on.
    pub fn hang(&self) {
        self.with_fake(Fake::hang);
    }

    /// End every connection to the fake's screen, which stays on.
    pub fn drop_screen(&self) {
        self.with_fake(Fake::drop_screen);
    }

    /// Whether the fake has a desktop too.
    pub fn add_desktop(&self, desktop: Desktop) {
        self.with_fake(|fake| fake.add_desktop(desktop));
    }

    /// What was done on the fake's desktop.
    pub fn done_on_desktop(&self) -> Vec<Action> {
        self.with_fake(Fake::done_on_desktop).unwrap_or_default()
    }

    /// Every byte that was sent to the fake's screen.
    pub fn typed(&self) -> Vec<u8> {
        self.with_fake(Fake::typed).unwrap_or_default()
    }

    /// What was typed in terminals on a fake computer.
    pub fn typed_in_terminals(&self) -> Vec<u8> {
        self.with_fake(Fake::typed_in_terminals).unwrap_or_default()
    }

    /// The command and the sizes of each terminal on a fake computer, in the order they came.
    pub fn terminals(&self) -> Vec<String> {
        self.with_fake(Fake::terminals).unwrap_or_default()
    }

    /// End the fake's terminals, because their program is over or because nobody knows any more.
    pub fn end_terminals(&self, is_over: bool) {
        self.with_fake(|fake| fake.end_terminals(is_over));
    }

    /// Let one command of a sandbox made with `fake_that_never_finishes` finish after all.
    pub fn finish_command(&self) {
        self.with_fake(Fake::finish_command);
    }

    /// Have every command of the fake print this.
    pub fn answer_commands(&self, printed: &str) {
        self.with_fake(|fake| fake.answer_commands(printed));
    }

    /// Have the next command of the fake with this in it print something, whatever the others do.
    pub fn answer_once(&self, part: &str, printed: &str) {
        self.with_fake(|fake| fake.answer_once(part, printed));
    }

    /// Have the next command of the fake with this in it fail.
    pub fn fail_once(&self, part: &str, printed: &str, exit_code: i32) {
        self.with_fake(|fake| fake.fail_once(part, printed, exit_code));
    }

    /// Have Codex make this picture on the fake whenever it's asked for one.
    pub fn paint(&self, picture: &[u8]) {
        self.with_fake(|fake| fake.paint(picture));
    }

    /// Whether a fake's commands take so long that they go on in the background.
    pub fn go_on(&self, goes_on: bool) {
        self.with_fake(|fake| fake.go_on(goes_on));
    }

    /// Whether the fake refuses to remove a computer, as Railway does when it's down.
    pub fn refuse_removals(&self, refuse: bool) {
        self.with_fake(|fake| fake.refuse_removals(refuse));
    }

    /// Whether the fake in a place refuses to start or answer.
    pub fn break_down(&self, place: Place, broken: bool) {
        if let Ok(mode) = self.at(place)
            && let Mode::Fake(fake) = &*mode
        {
            fake.break_down(broken);
        }
    }

    /// Whether a place has no Docker at all.
    pub fn uninstall(&self, place: Place) {
        if let Ok(mode) = self.at(place)
            && let Mode::Fake(fake) = &*mode
        {
            fake.uninstall();
        }
    }

    /// Have the fake computers in a place disappear, as when someone deletes them at the provider.
    pub fn lose(&self, place: Place) {
        if let Ok(mode) = self.at(place)
            && let Mode::Fake(fake) = &*mode
        {
            fake.lose();
        }
    }

    /// Keep fake computers from starting until this is dropped.
    pub async fn hold_starts(&self) -> Option<OwnedMutexGuard<()>> {
        let starts = self.with_fake(Fake::starts)?;

        Some(starts.lock_owned().await)
    }

    /// How often a fake sandbox was asked to start, also while it was on.
    pub fn start_attempts(&self) -> usize {
        self.with_fake(Fake::attempts).unwrap_or_default()
    }

    /// Keep a fake sandbox from being removed until this is dropped.
    pub async fn hold_removals(&self) -> Option<OwnedMutexGuard<()>> {
        let removals = self.with_fake(Fake::removals)?;

        Some(removals.lock_owned().await)
    }

    /// Fail to end one run's commands from now on, as if they kept others from starting.
    pub fn cling_to_runs(&self) {
        self.with_fake(Fake::cling_to_runs);
    }

    /// Whether a fake sandbox was interrupted.
    pub fn was_interrupted(&self) -> bool {
        self.with_fake(Fake::was_interrupted).unwrap_or_default()
    }

    /// The runs whose commands were ended in a fake sandbox, without stopping it.
    pub fn interrupted_runs(&self) -> Vec<(u64, Halt)> {
        self.with_fake(Fake::interrupted_runs).unwrap_or_default()
    }

    /// The commands a fake sandbox was asked to run.
    pub fn commands(&self) -> Vec<String> {
        self.with_fake(Fake::commands).unwrap_or_default()
    }
}

#[singleton]
async fn sandbox(config: Section<SandboxConfig>, client: Inject<Client>) -> laravel::Result<Sandbox> {
    let sandbox = Sandbox::docker(SandboxConfig::clone(&config)).recorded();

    crate::actions::places::open(&sandbox, &client).await?;

    Ok(sandbox)
}
