//! Where nanos' computers run, for the whole install.
//!
//! The owner chooses in Settings. Without a choice, the server's environment variables decide.
//! Changing the place moves nothing: nanos start with empty computers in the new one, and the old ones
//! stay as they are until the owner removes them or switches back.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use futures_util::{StreamExt, stream};
use laravel::db::Json;
use laravel::http::client::Client;
use laravel::model::{create, update};
use laravel::prelude::Inject;
use laravel::{crypt, db};
use serde::Serialize;
use tokio::time::timeout;

use super::bringing::{self, Progress};
use super::spaces;
use crate::actions::devices::Login;
use crate::config::services::RailwayConfig;
use crate::models::{CodingComputer, Computer, ComputerPlace, Nano, Person, Place, User};
use crate::services::feed::Feed;
use crate::services::runner::{Runner, Worker};
use crate::services::sandbox::{Build, Key, Sandbox, UNAVAILABLE};

/// The shortest key that still keeps most of itself secret when its last characters are shown.
const MIN_HINTED_KEY: usize = 12;
/// How long stopping the old computers may hold up a switch. What's left keeps running there.
const STOP_LIMIT: Duration = Duration::from_secs(30);
const CHECK_LIMIT: Duration = Duration::from_secs(20);
const AT_ONCE: usize = 8;
/// Setting up a place takes a few minutes, so after this it never will be.
const SETUP_LIMIT: Duration = Duration::from_mins(30);
const SETTING_UP: &str = "It's still being set up. That takes a few minutes.";

/// A place as the page shows it. Its key never leaves the server.
#[derive(Serialize)]
pub struct PlaceCard {
    place: Place,
    name: &'static str,
    chosen: bool,
    needs_key: bool,
    key: KeyCard,
    /// Whether its provider still has work to do before it can be used.
    setting_up: bool,
    /// Why it can't be used, unless it only needs a key.
    problem: Option<String>,
    /// How many computers were made here and not removed.
    computers: usize,
    /// How many of them belong to nanos of spaces the owner isn't in.
    others: usize,
    /// How far their files are, unless nanos use them now.
    files: Option<Progress>,
}

#[derive(Serialize)]
#[serde(tag = "from", rename_all = "snake_case")]
enum KeyCard {
    None,
    /// The server's environment variables.
    Server,
    Settings {
        hint: Option<String>,
        /// Whether the server's own key opens the same account, so computers there stay reachable.
        also_server: bool,
    },
}

/// Something the owner has to change first, in words for them.
pub struct Refusal(pub String);

impl Refusal {
    pub fn new(reason: impl Into<String>) -> Self {
        Self(reason.into())
    }
}

/// Connect a new sandbox to its places. One that can't be reached says so when it's used, so a bad
/// key never keeps the app from starting.
pub async fn open(sandbox: &Sandbox, client: &Client) -> laravel::Result<()> {
    let saved = ComputerPlace::query().get().await?;

    match server_key() {
        Some(Ok(key)) => sandbox.connect(key, client.clone()),
        Some(Err(problem)) => sandbox.block(Place::Railway, problem),
        None => {}
    }

    for place in &saved {
        match read_key(place) {
            Some(Ok(key)) => match not_set_up(place) {
                Some(problem) => sandbox.block(place.place, problem),
                None => sandbox.connect(key, client.clone()),
            },
            Some(Err(problem)) => sandbox.block(place.place, problem),
            None => {}
        }
    }

    let chosen = saved.iter().find(|place| place.chosen);
    sandbox.choose(chosen.map_or_else(server_choice, |place| place.place));

    Ok(())
}

/// Where computers are if nobody has chosen.
pub fn server_choice() -> Place {
    if server_key().is_some() {
        Place::Railway
    } else {
        Place::Local
    }
}

/// The key in the server's environment variables, or what's wrong with it.
fn server_key() -> Option<Result<Key, &'static str>> {
    let config = laravel::config();
    let config = config.section::<RailwayConfig>();
    let secret = config.token.clone().filter(|token| !token.is_empty())?;

    Some(match config.environment.clone() {
        Some(account) => Ok(Key {
            place: Place::Railway,
            secret,
            account,
        }),
        None => Err("RAILWAY_SANDBOX_TOKEN needs RAILWAY_ENVIRONMENT_ID, which Railway sets by itself."),
    })
}

/// Whether the server's own key opens this account.
fn server_reaches(place: Place, account: &str) -> bool {
    matches!(server_key(), Some(Ok(key)) if key.place == place && key.account == account)
}

/// Why a place can't be used yet, though there's a key.
fn not_set_up(place: &ComputerPlace) -> Option<&str> {
    place
        .setup_problem
        .as_deref()
        .or_else(|| place.setup.is_some().then_some(SETTING_UP))
}

fn read_key(saved: &ComputerPlace) -> Option<Result<Key, &'static str>> {
    let encrypted = saved.encrypted_key.as_ref()?;

    Some(match (crypt::decrypt_string(encrypted), saved.account.clone()) {
        (Ok(secret), Some(account)) => Ok(Key {
            place: saved.place,
            secret,
            account,
        }),
        _ => Err("The saved key can't be read, because this server's APP_KEY changed. Enter it again."),
    })
}

/// Where nanos have their computers now.
pub async fn current() -> laravel::Result<Place> {
    let chosen = ComputerPlace::query()
        .filter(ComputerPlace::chosen.eq(true))
        .first()
        .await?;

    Ok(chosen.map_or_else(server_choice, |place| place.place))
}

/// Whether the owner has chosen a place, rather than the server's configuration.
pub async fn is_chosen() -> laravel::Result<bool> {
    ComputerPlace::query()
        .filter(ComputerPlace::chosen.eq(true))
        .exists()
        .await
}

pub async fn cards(owner: &User, sandbox: &Sandbox) -> laravel::Result<Vec<PlaceCard>> {
    let mut saved: HashMap<Place, ComputerPlace> = ComputerPlace::query()
        .get()
        .await?
        .into_iter()
        .map(|place| (place.place, place))
        .collect();
    let mut cards = Vec::new();

    for place in Place::ALL {
        let saved = saved.remove(&place).filter(|place| place.encrypted_key.is_some());
        let setting_up = saved.as_ref().is_some_and(|saved| saved.setup.is_some());
        let key = match saved {
            Some(saved) => KeyCard::Settings {
                also_server: saved.account.is_some_and(|account| server_reaches(place, &account)),
                hint: saved.key_hint,
            },
            None if place == Place::Railway && server_key().is_some() => KeyCard::Server,
            None => KeyCard::None,
        };
        let has_key = !matches!(key, KeyCard::None);
        let left = left_in(place, owner, sandbox).await?;

        cards.push(PlaceCard {
            place,
            name: place.label(),
            chosen: sandbox.place() == place,
            needs_key: place.needs_key(),
            setting_up,
            problem: sandbox.problem(place).filter(|_| has_key && !setting_up),
            key,
            files: if sandbox.place() == place {
                None
            } else {
                Some(bringing::progress(place, sandbox).await?)
            },
            computers: left.computers,
            others: left.others,
        });
    }

    Ok(cards)
}

/// The computers in a place.
struct Left {
    computers: usize,
    /// Those of nanos in spaces the owner isn't in, and what others' coding agents run on.
    others: usize,
}

async fn left_in(place: Place, owner: &User, sandbox: &Sandbox) -> laravel::Result<Left> {
    let mut computers = Computer::query().filter(Computer::place.eq(place)).get().await?;
    // It removes its computer by itself...
    computers.retain(|computer| !sandbox.is_trying_out(&computer.sandbox));

    let own: Vec<u64> = spaces::nanos_of(owner).await?.iter().map(|nano| nano.id).collect();
    let mut others: HashSet<String> = Nano::query()
        .filter(Nano::id.is_not_in(own))
        .get()
        .await?
        .into_iter()
        .map(|nano| nano.sandbox)
        .collect();
    let coding = CodingComputer::query()
        .filter(CodingComputer::user_id.ne(owner.id))
        .get()
        .await?;
    others.extend(coding.into_iter().map(|computer| computer.sandbox));

    Ok(Left {
        others: computers
            .iter()
            .filter(|computer| others.contains(&computer.sandbox))
            .count(),
        computers: computers.len(),
    })
}

/// Why a key wasn't saved.
pub enum KeyRefusal {
    /// The key itself is no good.
    Key(Refusal),
    /// It's for another account.
    Account(Refusal),
}

impl From<Refusal> for KeyRefusal {
    fn from(refusal: Refusal) -> Self {
        Self::Account(refusal)
    }
}

/// Keep a key its provider has taken. With `forget`, it may be another account's, which leaves the
/// computers in the one before behind.
pub async fn connect(
    key: Key,
    forget: bool,
    owner: &User,
    login: &Login,
    sandbox: &Sandbox,
    client: &Client,
    runner: &Runner,
) -> laravel::Result<Result<(), KeyRefusal>> {
    let place = key.place;
    let refuse = |reason| Ok(Err(KeyRefusal::Key(Refusal(reason))));
    let _changing = sandbox.changing().await;

    let is_same = match is_same_account(&key, client).await? {
        Ok(is_same) => is_same,
        Err(reason) => return refuse(reason),
    };
    let is_unused = sandbox.place() != place && left_in(place, owner, sandbox).await?.computers == 0;

    if is_same || is_unused {
        let (key, setup) = match key.prepare(client).await {
            Ok(prepared) => prepared,
            Err(reason) => return refuse(reason),
        };
        login
            .transaction(async || write_key(&key, setup.clone(), owner).await)
            .await?;
        use_key(key, setup, sandbox, client);

        return Ok(Ok(()));
    }

    // With another account's key, the computers that are there would be lost without a word...
    let lost = async || -> laravel::Result<Option<KeyRefusal>> {
        let left = left_in(place, owner, sandbox).await?;

        Ok((left.computers > 0 && !forget).then(|| Refusal(left_behind(place, &left)).into()))
    };

    if let Some(refusal) = lost().await? {
        return Ok(Err(refusal));
    }

    if let Some(refusal) = still_bringing(sandbox) {
        return Ok(Err(refusal.into()));
    }

    let feed = laravel::resolve::<Feed>().await?;

    while_nanos_rest(owner, sandbox, runner, &feed, async || {
        // One may have started since, and nothing starts any more until this is done...
        if let Some(refusal) = lost().await? {
            return Ok(Err(refusal));
        }

        // Only now, as this can make something in the account...
        let (key, setup) = match key.prepare(client).await {
            Ok(prepared) => prepared,
            Err(reason) => return refuse(reason),
        };

        // The last time, because after this it can't go back...
        login.ensure().await?;
        stop_all(place, sandbox).await?;
        sandbox.forget_all(place).await?;

        // Nanos start empty, so what was brought here before can be brought again...
        if sandbox.place() == place {
            for other in Place::ALL.into_iter().filter(|other| *other != place) {
                bringing::start_over(other).await?;
            }
        }

        write_key(&key, setup.clone(), owner).await?;
        use_key(key, setup, sandbox, client);

        Ok(Ok(()))
    })
    .await
}

/// Whether a key is for the account whose computers are written down.
async fn is_same_account(key: &Key, client: &Client) -> laravel::Result<Result<bool, String>> {
    let account = account_of(key.place).await?;

    if account.is_none_or(|account| account == key.account) {
        return Ok(Ok(true));
    }

    let computers = Computer::query().filter(Computer::place.eq(key.place)).get().await?;
    let names: HashSet<String> = computers.into_iter().map(|computer| computer.sandbox).collect();

    if names.is_empty() {
        return Ok(Ok(false));
    }

    Ok(key.reaches_any(&names, client).await)
}

fn left_behind(place: Place, Left { computers, others }: &Left) -> String {
    let (count, them) = if *computers == 1 {
        ("1 computer".to_owned(), "it")
    } else {
        (format!("{computers} computers"), "them")
    };
    let whose = match (others, computers) {
        (0, _) => String::new(),
        (_, 1) => " It belongs to someone else.".to_owned(),
        (1, _) => " 1 of them belongs to someone else.".to_owned(),
        _ => format!(" {others} of them belong to other people."),
    };
    let name = place.label();

    format!(
        "This key is for another account or environment. You still have {count} with files in the one before.{whose} To keep \
         {them}, use a key for that one. Otherwise Nanocrew forgets {them}: nanos can't get those files back, and \
         you may go on paying for {them} until you delete {them} at {name} yourself."
    )
}

/// `setup` is what its provider still has to finish.
async fn write_key(key: &Key, setup: Option<String>, owner: &User) -> laravel::Result<()> {
    let encrypted_key = crypt::encrypt_string(&key.secret)?;
    let key_hint = (key.secret.len() >= MIN_HINTED_KEY).then(|| key.secret[key.secret.len() - 4..].to_owned());

    ComputerPlace::update_or_create(
        ComputerPlace::place.eq(key.place),
        create!(ComputerPlace {
            encrypted_key: Some(encrypted_key),
            key_hint: key_hint,
            account: Some(key.account.clone()),
            setup: setup,
            setup_problem: None,
            set_up_by: Some(owner.id),
            ..
        }),
    )
    .await?;

    Ok(())
}

fn use_key(key: Key, setup: Option<String>, sandbox: &Sandbox, client: &Client) {
    if setup.is_some() {
        sandbox.block(key.place, SETTING_UP);
    } else {
        sandbox.connect(key, client.clone());
    }
}

/// See how far places are that weren't ready when they were connected.
pub async fn follow_setups(
    sandbox: Inject<Sandbox>,
    client: Inject<Client>,
    feed: Inject<Feed>,
) -> laravel::Result<()> {
    let unfinished = ComputerPlace::query()
        .filter(ComputerPlace::setup.is_not_null())
        .get()
        .await?;

    for place in unfinished {
        let (Some(key), Some(setup)) = (read_key(&place), &place.setup) else {
            continue;
        };
        let label = place.place.label();
        let is_late = place.updated_at < laravel::now().timestamp() - SETUP_LIMIT;

        let done = match key {
            Err(problem) => Err(problem.to_owned()),
            Ok(key) => match key.follow(setup, &client).await {
                Ok(Build::Ready) => Ok(key),
                Ok(Build::Failed(reason)) => Err(format!(
                    "{label} couldn't set it up. Enter the key again to try once more. {reason}"
                )),
                Ok(Build::Going) | Err(_) if is_late => Err(format!(
                    "{label} took too long to set it up. Enter the key again to try once more."
                )),
                Ok(Build::Going) => continue,
                Err(error) => {
                    tracing::warn!(place = label, %error, "couldn't see how far a place is");
                    continue;
                }
            },
        };
        let problem = done.as_ref().err().cloned();

        // Someone may have entered another key meanwhile...
        let _changing = sandbox.changing().await;
        let saved = update!(
            ComputerPlace::query()
                .filter(ComputerPlace::id.eq(place.id))
                .filter(ComputerPlace::setup.eq(setup.as_str())) {
                setup: None,
                setup_problem: problem.clone(),
            }
        )
        .await?;

        if saved == 0 {
            continue;
        }

        match done {
            Ok(key) => sandbox.connect(key, Client::clone(&client)),
            Err(problem) => sandbox.block(place.place, &problem),
        }

        if let Some(user_id) = place.set_up_by
            && let Some(user) = User::find(user_id).await?
        {
            feed.person_changed(&user);
        }
    }

    Ok(())
}

/// The account whose key opens a place now.
async fn account_of(place: Place) -> laravel::Result<Option<String>> {
    let saved = ComputerPlace::query()
        .filter(ComputerPlace::place.eq(place))
        .first()
        .await?
        .and_then(|place| place.account);

    Ok(saved.or_else(|| {
        server_key()
            .and_then(Result::ok)
            .filter(|key| key.place == place)
            .map(|key| key.account)
    }))
}

/// Delete a place's key, and forget the computers there, unless the server's own key still reaches them.
/// They aren't removed: this is also the way out when the account is gone.
pub async fn disconnect(place: Place, sandbox: &Sandbox, client: &Client) -> laravel::Result<Result<(), Refusal>> {
    let _changing = sandbox.changing().await;

    if sandbox.place() == place {
        return Ok(Err(Refusal::new(
            "Nanos have their computers here. Choose another place first.",
        )));
    }

    let saved = ComputerPlace::query()
        .filter(ComputerPlace::place.eq(place))
        .filter(ComputerPlace::encrypted_key.is_not_null())
        .first()
        .await?;

    if let Some(refusal) = still_bringing(sandbox) {
        return Ok(Err(refusal));
    }

    // Forgetting its computers would leave them running, and the key would be back at once...
    if saved.is_none() && sandbox.problem(place).is_none() {
        return Ok(Err(Refusal::new(
            "This key is in the server's configuration. Take it out there first.",
        )));
    }

    ComputerPlace::query()
        .filter(ComputerPlace::place.eq(place))
        .delete()
        .await?;
    sandbox.disconnect(place);

    let account = saved.and_then(|saved| saved.account);

    if !account.is_some_and(|account| server_reaches(place, &account)) {
        sandbox.forget_all(place).await?;
    }

    if let Some(Ok(key)) = server_key()
        && key.place == place
    {
        sandbox.connect(key, client.clone());
    }

    Ok(Ok(()))
}

/// Give nanos their computers in this place from now on.
pub async fn choose(
    place: Place,
    owner: &User,
    sandbox: &Sandbox,
    runner: &Runner,
    feed: &Feed,
) -> laravel::Result<Result<(), Refusal>> {
    let _changing = sandbox.changing().await;
    let before = sandbox.place();

    if before == place {
        save_choice(place).await?;

        return Ok(Ok(()));
    }

    if let Some(refusal) = still_bringing(sandbox) {
        return Ok(Err(refusal));
    }

    // Otherwise nobody notices until a nano needs its computer...
    if let Err(refusal) = check(place, sandbox).await {
        return Ok(Err(refusal));
    }

    while_nanos_rest(owner, sandbox, runner, feed, async || {
        switch(before, place, sandbox).await?;
        // They start empty there...
        CodingComputer::query().update().agents(Json(Vec::new())).await?;

        Ok(Ok(()))
    })
    .await
}

/// Change something about every nano's computer while none of them can work, and no computer starts.
async fn while_nanos_rest<Refused: From<Refusal>>(
    owner: &User,
    sandbox: &Sandbox,
    runner: &Runner,
    feed: &Feed,
    change: impl AsyncFnOnce() -> laravel::Result<Result<(), Refused>>,
) -> laravel::Result<Result<(), Refused>> {
    let mut held = HashMap::new();
    let busy = hold_all(&mut held, runner).await;

    let result = match busy {
        // One of a space they aren't in is none of the owner's business...
        Ok(Some(nano)) => spaces::role(owner, nano.space_id).await.map(|role| {
            Err(match role {
                Some(_) => Refusal(format!(
                    "{} is working. Stop it first, or wait until it's done.",
                    nano.name
                )),
                None => Refusal::new("Someone else's nano is working. Try again when it's done."),
            }
            .into())
        }),
        Ok(None) => {
            let _closed = sandbox.close();
            change().await
        }
        Err(error) => Err(error),
    };

    // Messages sent meanwhile are waiting for this...
    for (nano_id, (nano, worker)) in held {
        drop(worker);
        runner.wake(nano_id)?;
        feed.changed(&nano);
    }

    result
}

/// Reserve every nano. Returns one that's working, if there is one.
async fn hold_all(held: &mut HashMap<u64, (Nano, Worker)>, runner: &Runner) -> laravel::Result<Option<Nano>> {
    loop {
        let before = held.len();

        for nano in Nano::query().get().await? {
            if held.contains_key(&nano.id) {
                continue;
            }

            let Some(worker) = runner.reserve_computer(nano.id) else {
                return Ok(Some(nano));
            };
            held.insert(nano.id, (nano, worker));
        }

        // Someone may have hired another one meanwhile...
        if held.len() == before {
            return Ok(None);
        }
    }
}

async fn switch(before: Place, place: Place, sandbox: &Sandbox) -> laravel::Result<()> {
    stop_all(before, sandbox).await?;
    // Nanos have worked there since anything was last brought over from it...
    bringing::start_over(before).await?;
    save_choice(place).await?;
    sandbox.choose(place);

    Ok(())
}

/// Stop the computers in a place that nanos leave. Commands can leave programs running, and nobody
/// would see them there. Files stay.
async fn stop_all(place: Place, sandbox: &Sandbox) -> laravel::Result<()> {
    let old = Computer::query().filter(Computer::place.eq(place)).get().await?;

    let stopped = stream::iter(old).for_each_concurrent(AT_ONCE, async |computer| {
        if let Err(error) = sandbox.interrupt_at(place, &computer.sandbox).await {
            tracing::warn!(sandbox = computer.sandbox, %error, "couldn't stop a computer before a switch");
        }
    });

    if timeout(STOP_LIMIT, stopped).await.is_err() {
        tracing::warn!("some computers may still be running where they were before the switch");
    }

    Ok(())
}

async fn save_choice(place: Place) -> laravel::Result<()> {
    db::transaction(async |_tx| {
        update!(ComputerPlace::query().filter(ComputerPlace::place.ne(place)) { chosen: false }).await?;
        ComputerPlace::update_or_create(
            ComputerPlace::place.eq(place),
            create!(ComputerPlace { chosen: true, .. }),
        )
        .await?;

        Ok(())
    })
    .await
}

/// Whether a place answers and takes the key, if it needs one. It starts nothing there and wakes no machine,
/// so a computer can still fail to start: only `test` finds that out. What's said is for whoever runs the
/// install.
pub async fn check(place: Place, sandbox: &Sandbox) -> Result<(), Refusal> {
    match timeout(CHECK_LIMIT, sandbox.check(place)).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(error)) => Err(Refusal(explain(&error))),
        Err(_) => Err(Refusal::new(format!("{} isn't answering. Try again.", place.label()))),
    }
}

/// Really start a computer in a place, use it and remove it.
pub async fn test(place: Place, sandbox: &Sandbox) -> Result<(), Refusal> {
    sandbox.try_out(place).await.map_err(|error| Refusal(explain(&error)))
}

fn still_bringing(sandbox: &Sandbox) -> Option<Refusal> {
    sandbox
        .is_bringing_any()
        .then(|| Refusal::new("Files are still being brought over. Try again when that's done."))
}

/// Remove the computers a switch left in a place, with their files.
pub async fn clear(place: Place, sandbox: &Sandbox) -> laravel::Result<Result<(), Refusal>> {
    let _changing = sandbox.changing().await;

    if sandbox.place() == place {
        return Ok(Err(Refusal::new(
            "Nanos use these computers now. Reset one from its own page.",
        )));
    }

    if let Some(refusal) = still_bringing(sandbox) {
        return Ok(Err(refusal));
    }

    let old = Computer::query().filter(Computer::place.eq(place)).get().await?;
    let total = old.len();
    let failures: Vec<laravel::Error> = stream::iter(old)
        .map(async |computer| sandbox.remove_from(place, &computer.sandbox).await.err())
        .buffer_unordered(AT_ONCE)
        .filter_map(std::future::ready)
        .collect()
        .await;

    Ok(match failures.first() {
        None => Ok(()),
        Some(error) => Err(Refusal(format!(
            "{} of {total} couldn't be removed. {}",
            failures.len(),
            explain(error)
        ))),
    })
}

/// What someone who uses a nano hears when its computer can't be used. What a provider says can be about
/// the account, so that's only for whoever runs the install.
pub async fn told(error: laravel::Error, person: impl Into<Person>) -> laravel::Error {
    if error.status() != UNAVAILABLE {
        return error;
    }

    match User::runs_install(person.into().id()).await {
        Ok(true) => error,
        Ok(false) => without_reason(),
        Err(failed) => failed,
    }
}

/// The same for what a nano hears. It may repeat that to anyone who's ever in its space, so it only learns
/// where the reason is.
pub fn told_in_chat(error: laravel::Error) -> laravel::Error {
    if error.status() == UNAVAILABLE {
        without_reason()
    } else {
        error
    }
}

fn without_reason() -> laravel::Error {
    laravel::abort_with(
        UNAVAILABLE,
        "The computer isn't available. Whoever set up Nanocrew can see why, in the nano's Computer panel.",
    )
}

/// What went wrong, for the owner. Our own faults are only logged.
pub fn explain(error: &laravel::Error) -> String {
    if error.status().is_server_error() {
        tracing::error!(%error, "couldn't use a place for computers");

        return "Something went wrong here. The server's log says what.".to_owned();
    }

    error.to_string()
}
