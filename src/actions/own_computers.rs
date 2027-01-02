//! Computers of people's own: how one gets connected, which nanos may use it, and what's said on its line.

use std::time::Duration;

use laravel::crypt::{decrypt_string, encrypt_string};
use laravel::db;
use laravel::model::{create, update};
use laravel::time::{SignedDuration, Timestamp};
use serde::Serialize;
use tokio::sync::Semaphore;
use tokio::sync::mpsc::{Receiver, Sender, unbounded_channel};
use tokio::time::{Instant, MissedTickBehavior, interval, timeout, timeout_at};

use crate::actions::audit;
use crate::actions::devices::Login;
use crate::actions::keychain::{Access, own_nanos};
use crate::actions::own_commands;
use crate::models::{About, Did, Nano, OwnComputer, OwnComputerCode, OwnComputerKey, Person, Run, User};
use crate::services::feed::Feed;
use crate::services::hidden;
use crate::services::own_computers::Lines;
use crate::services::own_computers::protocol::{
    Broken, Code, FromComputer, GONE_AFTER_SECS, Hello, Keys, Meeting, Opening, PING_EVERY_SECS, Sealed, ToComputer,
    Why, from_hex, hex,
};
use crate::services::strangers::Stranger;

/// How long a code works.
const CODE_LASTS: SignedDuration = SignedDuration::from_mins(10);
const MAX_COMPUTERS: usize = 20;
const MAX_NAME_CHARS: usize = 80;
/// How long a program gets to say who it is.
pub const SAYS_WHO_WITHIN: Duration = Duration::from_secs(10);
/// How many computers can be connected. Strangers have their own room, so they can't take this.
static ROOM: Semaphore = Semaphore::const_new(500);

/// A new code. This is the only time it can be read.
#[derive(Clone, Serialize)]
pub struct Offered {
    pub code: String,
    pub expires_at: Timestamp,
}

/// A computer as its owner sees it.
#[derive(Serialize)]
pub struct ComputerCard {
    id: u64,
    name: String,
    system: String,
    runs_as: String,
    version: String,
    note: String,
    asks: bool,
    all_nanos: bool,
    nano_ids: Vec<u64>,
    is_connected: bool,
    /// Its owner stopped it there.
    paused: bool,
    /// Another program came with its key.
    replaced_at: Option<Timestamp>,
    last_seen_at: Option<Timestamp>,
    /// How many commands run there now.
    running: u64,
}

/// What's wrong with a change, by the field it's about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadComputer {
    /// Another one has it.
    Name,
}

pub async fn cards(person: impl Into<Person>) -> laravel::Result<Vec<ComputerCard>> {
    let lines = laravel::resolve::<Lines>().await?;
    let mut cards = Vec::new();

    for computer in all(person.into()).await? {
        cards.push(ComputerCard {
            id: computer.id,
            nano_ids: computer.nanos.iter().map(|nano| nano.id).collect(),
            name: computer.name,
            system: computer.system,
            runs_as: computer.runs_as,
            version: computer.version,
            note: computer.note,
            asks: computer.asks,
            all_nanos: computer.all_nanos,
            is_connected: lines.is_open(computer.id),
            paused: computer.paused,
            replaced_at: computer.replaced_at,
            last_seen_at: computer.last_seen_at,
            running: own_commands::running_on(computer.id).await?,
        });
    }

    Ok(cards)
}

/// The computers a nano may use when it works for this person. Nobody's run ever gets someone else's.
pub async fn usable(nano: &Nano, person: Person) -> laravel::Result<Vec<OwnComputer>> {
    let mut computers = all(person).await?;
    computers.retain(|computer| computer.all_nanos || computer.nanos.iter().any(|known| known.id == nano.id));

    Ok(computers)
}

async fn all(person: Person) -> laravel::Result<Vec<OwnComputer>> {
    OwnComputer::query()
        .with(OwnComputer::nanos)
        .filter(OwnComputer::user_id.eq(person.id()))
        .order_by(OwnComputer::id.asc())
        .get()
        .await
}

pub async fn is_connected(computer: &OwnComputer) -> bool {
    match laravel::resolve::<Lines>().await {
        Ok(lines) => lines.is_open(computer.id),
        Err(error) => {
            laravel::report(error);
            false
        }
    }
}

/// The computers a nano has in one run. See `own_commands::can_run`.
pub async fn for_run(nano: &Nano, run: &Run) -> laravel::Result<Vec<OwnComputer>> {
    if own_commands::can_run(run) {
        usable(nano, run.into()).await
    } else {
        Ok(Vec::new())
    }
}

/// Make a code that connects one computer for this person. Any older one stops working.
pub async fn offer(user: &User, login: &Login) -> laravel::Result<Offered> {
    let code = Code::new()?;
    let secret = encrypt_string(&hex(&code.secret))?;
    let expires_at = laravel::now().timestamp() + CODE_LASTS;

    login
        .transaction(async || {
            OwnComputerCode::query()
                .filter(OwnComputerCode::user_id.eq(user.id))
                .delete()
                .await?;

            create!(OwnComputerCode {
                user_id: user.id,
                device_id: login.device_id(),
                code: code.id.as_str(),
                encrypted_secret: secret.as_str(),
                expires_at: expires_at,
            })
            .await
        })
        .await?;

    Ok(Offered {
        code: code.to_string(),
        expires_at,
    })
}

pub async fn change(
    computer: &OwnComputer,
    login: &Login,
    name: &str,
    note: &str,
    access: &Access<'_>,
) -> laravel::Result<Result<(), BadComputer>> {
    let nano_ids = own_nanos(computer.user_id, access.nano_ids).await?;
    let name = name.trim();

    login
        .transaction(async || {
            // A nano picks one by its name...
            if is_taken(computer.user_id, name, Some(computer.id)).await? {
                return Ok(Err(BadComputer::Name));
            }

            let computer = OwnComputer::find_or_fail(computer.id).await?;
            OwnComputer::query()
                .filter(OwnComputer::id.eq(computer.id))
                .update()
                .name(name)
                .note(note.trim())
                .asks(access.asks)
                .all_nanos(access.all_nanos)
                // They've seen it by now...
                .replaced_at(None::<Timestamp>)
                .await?;
            computer.nanos().sync(&nano_ids).await?;
            tell(computer.user_id).await?;

            Ok(Ok(()))
        })
        .await
}

/// Let go of a computer. What nanos run there ends, also if it's offline: its program ends commands by itself when it
/// can't reach us, and forgets its key once it hears of this.
pub async fn disconnect(computer: OwnComputer) -> laravel::Result<()> {
    let (id, user_id) = (computer.id, computer.user_id);

    db::transaction(async |_tx| {
        computer.delete().await?;
        tell(user_id).await
    })
    .await?;

    let lines = laravel::resolve::<Lines>().await?;
    lines.end(id);
    // Whoever waits for a command there needn't any more...
    lines.heard();

    Ok(())
}

/// Someone leaves the space these nanos are in. Do it in the transaction that ends their work there.
pub async fn leave(person: Person, nanos: &[Nano]) -> laravel::Result<()> {
    let nano_ids: Vec<u64> = nanos.iter().map(|nano| nano.id).collect();

    for computer in all(person).await? {
        let kept: Vec<u64> = computer
            .nanos
            .iter()
            .map(|nano| nano.id)
            .filter(|id| !nano_ids.contains(id))
            .collect();

        if kept.len() < computer.nanos.len() {
            computer.nanos().sync(&kept).await?;
        }
    }

    Ok(())
}

async fn is_taken(user_id: u64, name: &str, except: Option<u64>) -> laravel::Result<bool> {
    let theirs = OwnComputer::query()
        .filter(OwnComputer::user_id.eq(user_id))
        .get()
        .await?;

    Ok(theirs
        .iter()
        .any(|other| Some(other.id) != except && other.name == name))
}

async fn tell(user_id: u64) -> laravel::Result<()> {
    db::after_commit(async move || {
        let user = User::find_or_fail(user_id).await?;
        laravel::resolve::<Feed>().await?.person_changed(&user);

        Ok(())
    })
    .await
}

/// This install's key, which is made when it's first needed.
async fn own_keys() -> laravel::Result<Keys> {
    let saved = db::transaction(async |_tx| {
        if let Some(saved) = OwnComputerKey::query()
            .order_by(OwnComputerKey::id.asc())
            .first()
            .await?
        {
            return Ok(saved);
        }

        let keys = Keys::new()?;

        create!(OwnComputerKey {
            public_key: hex(&keys.public),
            encrypted_private_key: encrypt_string(&hex(&keys.private))?,
        })
        .await
    })
    .await?;
    let read = |key: &str| from_hex(key).ok_or(Broken);

    Ok(Keys {
        private: read(&decrypt_string(&saved.encrypted_private_key)?)?,
        public: read(&saved.public_key)?,
    })
}

/// What carries a line's messages. It ends when either side is dropped.
pub struct Wire {
    heard: Receiver<Vec<u8>>,
    says: Sender<Vec<u8>>,
    pub ping_every: Duration,
    /// How long the other side may say nothing.
    pub gone_after: Duration,
    /// Its place among those who haven't shown who they are.
    pub stranger: Option<Stranger>,
}

impl Wire {
    pub fn new(heard: Receiver<Vec<u8>>, says: Sender<Vec<u8>>) -> Self {
        Self {
            heard,
            says,
            ping_every: Duration::from_secs(PING_EVERY_SECS),
            gone_after: Duration::from_secs(GONE_AFTER_SECS),
            stranger: None,
        }
    }

    async fn hear(&mut self) -> Result<Vec<u8>, Broken> {
        self.heard.recv().await.ok_or(Broken)
    }

    async fn say(&self, part: Vec<u8>) -> Result<(), Broken> {
        self.says.send(part).await.map_err(|_| Broken)
    }

    async fn say_sealed(&self, sealed: &mut Sealed, message: &ToComputer) -> Result<(), Broken> {
        for part in sealed.seal(message)? {
            self.say(part).await?;
        }

        Ok(())
    }

    async fn hear_sealed(&mut self, sealed: &mut Sealed) -> Result<FromComputer, Broken> {
        loop {
            if let Some(message) = sealed.open(&self.hear().await?)? {
                return Ok(message);
            }
        }
    }
}

/// Who opened a line, once they've shown it.
enum Caller {
    /// Someone with this code.
    New { code: OwnComputerCode, key: String },
    /// Whoever has this key.
    Known { key: String },
}

/// Speak with whoever opened a line. Anyone can open one, and hears nothing from us before they've shown that they
/// have a code or know our key. Until they've also shown their own, nothing happens.
pub async fn carry(mut wire: Wire) -> laravel::Result<()> {
    let mut stranger = wire.stranger.take();
    let meeting = timeout(SAYS_WHO_WITHIN, meet(&mut wire));
    let met = match &mut stranger {
        Some(stranger) => stranger.hear(meeting).await.unwrap_or(Ok(Ok(None))),
        None => meeting.await,
    }
    .unwrap_or(Ok(None))?;
    let Some((caller, mut sealed, hello)) = met else {
        return Ok(());
    };

    match caller {
        Caller::New { code, key } => {
            if let Some(computer) = pair(&code, &key, &hello).await? {
                let _ = wire
                    .say_sealed(&mut sealed, &ToComputer::Welcome { name: computer.name })
                    .await;
            }

            Ok(())
        }
        Caller::Known { key } => {
            // It comes back in a while...
            let Ok(_place) = ROOM.try_acquire() else {
                return Ok(());
            };
            let Some(computer) = returns(&key, &hello).await? else {
                let goodbye = ToComputer::Goodbye { why: Why::Disconnected };
                let _ = wire.say_sealed(&mut sealed, &goodbye).await;

                return Ok(());
            };

            drop(stranger);

            follow(computer, wire, sealed, &hello.session).await
        }
    }
}

/// Find out who opened a line. Whatever doesn't fit gets no answer at all.
async fn meet(wire: &mut Wire) -> laravel::Result<Option<(Caller, Sealed, Hello)>> {
    let Ok(first) = wire.hear().await else {
        return Ok(None);
    };

    let (caller, mut sealed) = match Opening::read(&first) {
        Ok(Opening::Pairs { id, rest }) => {
            let code = OwnComputerCode::query()
                .filter(OwnComputerCode::code.eq(id))
                .filter(OwnComputerCode::expires_at.gt(laravel::now().timestamp()))
                .first()
                .await?;
            let Some(code) = code else { return Ok(None) };
            let secret = from_hex(&decrypt_string(&code.encrypted_secret)?).unwrap_or_default();
            let Some(shown) = Code::of(&code.code, &secret) else {
                return Ok(None);
            };
            let Ok((key, sealed)) = answer_pairing(wire, &own_keys().await?, &shown, rest).await else {
                return Ok(None);
            };

            (Caller::New { code, key }, sealed)
        }
        Ok(Opening::Connects { rest }) => {
            let Ok((key, sealed)) = answer(wire, &own_keys().await?, rest).await else {
                return Ok(None);
            };

            (Caller::Known { key }, sealed)
        }
        Ok(Opening::OtherVersion) | Err(_) => return Ok(None),
    };

    // Only now it's sure that they have the key they showed, and didn't just repeat what someone else once sent...
    Ok(match wire.hear_sealed(&mut sealed).await {
        Ok(FromComputer::Hello(hello)) => Some((caller, sealed, hello)),
        _ => None,
    })
}

async fn answer_pairing(wire: &mut Wire, keys: &Keys, code: &Code, first: &[u8]) -> Result<(String, Sealed), Broken> {
    let mut meeting = Meeting::answer_pairing(keys, code)?;
    meeting.hear(first)?;
    let answer = meeting.say()?;
    wire.say(answer).await?;
    let last = wire.hear().await?;
    meeting.hear(&last)?;
    let key = hex(&meeting.their_key().ok_or(Broken)?);

    Ok((key, meeting.done()?))
}

async fn answer(wire: &mut Wire, keys: &Keys, first: &[u8]) -> Result<(String, Sealed), Broken> {
    let mut meeting = Meeting::answer(keys)?;
    meeting.hear(first)?;
    let key = hex(&meeting.their_key().ok_or(Broken)?);
    let answer = meeting.say()?;
    wire.say(answer).await?;

    Ok((key, meeting.done()?))
}

/// Use up a code for a new computer. Nothing if someone else was faster, or whoever made the code logged out.
async fn pair(code: &OwnComputerCode, key: &str, hello: &Hello) -> laravel::Result<Option<OwnComputer>> {
    db::transaction(async |_tx| {
        let used = OwnComputerCode::query()
            .filter(OwnComputerCode::id.eq(code.id))
            .delete()
            .await?;
        let theirs = OwnComputer::query()
            .filter(OwnComputer::user_id.eq(code.user_id))
            .count()
            .await?;

        if used == 0 || theirs as usize >= MAX_COMPUTERS {
            return Ok(None);
        }

        let computer = create!(OwnComputer {
            user_id: code.user_id,
            name: free_name(code.user_id, &short(&hello.name, "Computer")).await?,
            public_key: key,
            system: short(&hello.system, "unknown"),
            runs_as: short(&hello.runs_as, "unknown"),
            version: short(&hello.version, "unknown"),
            asks: true,
            // Nobody but its owner says which nanos may use it...
            all_nanos: false,
            paused: hello.paused,
        })
        .await?;
        let owner = User::find_or_fail(code.user_id).await?;
        audit::by(&owner, Did::OwnComputerConnected)
            .about(About::OwnComputer, computer.id)
            .save()
            .await?;
        tell(code.user_id).await?;

        Ok(Some(computer))
    })
    .await
}

async fn free_name(user_id: u64, name: &str) -> laravel::Result<String> {
    let mut free = name.to_owned();
    let mut n = 2;

    while is_taken(user_id, &free, None).await? {
        free = format!("{name} {n}");
        n += 1;
    }

    Ok(free)
}

/// What a computer says about itself, as one short line that shows all that's in it.
fn short(text: &str, without: &str) -> String {
    let text = hidden::strip(text).split_whitespace().collect::<Vec<_>>().join(" ");
    let text: String = text.chars().take(MAX_NAME_CHARS).collect();

    if text.is_empty() { without.to_owned() } else { text }
}

/// Find the computer with this key, and save what it says about itself now.
async fn returns(key: &str, hello: &Hello) -> laravel::Result<Option<OwnComputer>> {
    db::transaction(async |_tx| {
        let found = OwnComputer::query()
            .filter(OwnComputer::public_key.eq(key))
            .first()
            .await?;
        let Some(mut computer) = found else { return Ok(None) };

        update!(computer {
            system: short(&hello.system, "unknown"),
            runs_as: short(&hello.runs_as, "unknown"),
            version: short(&hello.version, "unknown"),
            paused: hello.paused,
            last_seen_at: Some(laravel::now().timestamp()),
        })
        .await?;
        tell(computer.user_id).await?;

        Ok(Some(computer))
    })
    .await
}

/// Say and hear everything on a computer's line, until it's over.
async fn follow(computer: OwnComputer, mut wire: Wire, mut sealed: Sealed, session: &str) -> laravel::Result<()> {
    let lines = laravel::resolve::<Lines>().await?;
    let (say, mut to_say) = unbounded_channel();
    let held = lines.hold(computer.id, session, say);

    if held.replaces_another {
        OwnComputer::query()
            .filter(OwnComputer::id.eq(computer.id))
            .update()
            .replaced_at(Some(laravel::now().timestamp()))
            .await?;
    }

    // Disconnected while its line opened, so `end` may not have found it...
    if OwnComputer::find(computer.id).await?.is_none() {
        lines.end(computer.id);
    } else {
        let mut first = vec![ToComputer::Welcome {
            name: computer.name.clone(),
        }];
        first.extend(own_commands::left_open(computer.id).await?);

        for message in first {
            if wire.say_sealed(&mut sealed, &message).await.is_err() {
                return Ok(());
            }
        }
    }

    tell(computer.user_id).await?;
    lines.heard();
    let mut pings = interval(wire.ping_every);
    pings.set_missed_tick_behavior(MissedTickBehavior::Delay);
    // Not a new one for each turn of the loop, or every ping would put it off...
    let mut gone_at = Instant::now() + wire.gone_after;

    let result = loop {
        tokio::select! {
            heard = timeout_at(gone_at, wire.hear_sealed(&mut sealed)) => {
                let Ok(Ok(message)) = heard else { break Ok(()) };
                gone_at = Instant::now() + wire.gone_after;

                if let Err(error) = hear(&computer, message).await {
                    break Err(error);
                }

                lines.heard();
            }
            message = to_say.recv() => {
                // Another line has taken its place...
                let Some(message) = message else { break Ok(()) };
                let is_over = matches!(message, ToComputer::Goodbye { .. });

                if wire.say_sealed(&mut sealed, &message).await.is_err() || is_over {
                    break Ok(());
                }
            }
            _ = pings.tick() => {
                if wire.say_sealed(&mut sealed, &ToComputer::Ping).await.is_err() {
                    break Ok(());
                }
            }
        }
    };

    drop(held);
    OwnComputer::query()
        .filter(OwnComputer::id.eq(computer.id))
        .update()
        .last_seen_at(Some(laravel::now().timestamp()))
        .await?;
    tell(computer.user_id).await?;

    result
}

async fn hear(computer: &OwnComputer, message: FromComputer) -> laravel::Result<()> {
    match message {
        FromComputer::Report(report) => own_commands::hear(computer, report).await,
        FromComputer::Paused { paused } => {
            let is_new = OwnComputer::find(computer.id)
                .await?
                .is_some_and(|computer| computer.paused != paused);

            if is_new {
                OwnComputer::query()
                    .filter(OwnComputer::id.eq(computer.id))
                    .update()
                    .paused(paused)
                    .await?;
                tell(computer.user_id).await?;
            }

            Ok(())
        }
        FromComputer::Hello(_) | FromComputer::Pong | FromComputer::Unknown => Ok(()),
    }
}
