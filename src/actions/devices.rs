//! Where someone is logged in.

use std::collections::BTreeSet;
use std::time::Duration;

use laravel::cache;
use laravel::cookie::Cookie;
use laravel::db;
use laravel::hash::PasswordHash;
use laravel::http::Request;
use laravel::model::{create, update};
use laravel::session::Session;
use laravel::time::{Timestamp, ToSpan};
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast::error::RecvError;
use tokio::time::timeout;

use crate::actions::audit;
use crate::actions::confirmations::Confirmation;
use crate::actions::invites::hash;
use crate::actions::sso;
use crate::models::{
    ChatCode, Device, Did, MailCode, OwnComputerCode, Person, PushSubscription, SsoSetting, TelegramCode, User,
};
use crate::services::feed::{Audience, Feed, FeedEvent};

/// Which device a session belongs to.
const HELD: &str = "device";
/// Keeps a browser one device, also when its session has expired. It isn't encrypted, because it says
/// nothing and `keep_new_cookies` reads it before anything else does.
pub const COOKIE: &str = "device";
/// When a session showed who it is with single sign-on, until that's saved with its device.
const PROVED: &str = "sso_at";
/// How long a login with single sign-on counts, when that's required. Someone who can't log in at the
/// provider any more is out after that.
const SSO_DAYS: i64 = 7;
/// The framework's own, which logs someone in again without a session.
const REMEMBER_COOKIE: &str = "remember_web";
/// Where the framework says in a session whose it is.
const LOGGED_IN: &str = "_auth.web";

const TOKEN_CHARS: usize = 40;
const MAX_AGENT_CHARS: usize = 400;
/// How exact it is when someone was last seen, so not every request writes something.
const SEEN_MINUTES: i64 = 5;
/// How many one person can have. Past that, the ones not seen for longest are logged out.
const MAX: u64 = 100;
/// How long browsers remember someone, at most.
const REMEMBERED_DAYS: i64 = 400;

/// How long a request with replaced cookies may still be on its way.
const LATE_SECONDS: i64 = 5;
/// How long a request can take.
const REPLACED_MINUTES: i64 = 60;
/// How close together requests of one browser come, when it opens a page.
const TOGETHER_SECONDS: i64 = 10;

/// Whether a session holds someone's login. A test that acts as someone has none.
pub fn has_login(session: &Session) -> bool {
    session.has(LOGGED_IN)
}

/// The device this session is on.
pub fn current(session: &Session) -> Option<u64> {
    session.get(HELD)
}

/// What a browser says about itself.
pub struct Browser {
    token: Option<String>,
    agent: String,
    remember_hash: Option<String>,
}

#[derive(Deserialize)]
struct Remembered {
    token: String,
}

impl Browser {
    pub fn of(request: &Request) -> Self {
        let remembered = request
            .cookie(REMEMBER_COOKIE)
            .and_then(|cookie| serde_json::from_str::<Remembered>(&cookie).ok());

        Self {
            token: request.cookie(COOKIE),
            agent: request
                .header("user-agent")
                .unwrap_or_default()
                .chars()
                .take(MAX_AGENT_CHARS)
                .collect(),
            remember_hash: remembered.map(|remembered| hash(&remembered.token)),
        }
    }

    /// With the token it only gets now that someone logs in.
    pub fn remembers(self, user: &User) -> Self {
        Self {
            remember_hash: user.remember_token.as_ref().map(|token| hash(token.as_str())),
            ..self
        }
    }
}

/// The cookie of a browser that this server knows it by.
pub fn cookie_of(request: &Request) -> Option<String> {
    request.cookie(COOKIE).map(|token| hash(&token))
}

pub fn is_new_cookie(header: &str) -> bool {
    header
        .strip_prefix(COOKIE)
        .and_then(|rest| rest.strip_prefix('='))
        .is_some_and(|rest| !rest.starts_with(';'))
}

/// Whether a request was sent before its browser got new cookies in place of these. What it's told about
/// cookies would come after them, and log it out.
pub async fn is_late(cookie: &str, began_at: Timestamp) -> bool {
    match cache::get::<i64>(&replaced(cookie)).await {
        Ok(at) => at.is_some_and(|at| at + LATE_SECONDS * 1000 > began_at.as_millisecond()),
        // At worst someone has to log in again, and without this no page would open at all...
        Err(error) => {
            tracing::warn!(%error, "couldn't look up whether a browser got new cookies");
            false
        }
    }
}

/// The login a request came with. It counted when the request began, but someone may log out everywhere
/// else before it's done. So whatever lets something in for longer is saved in a transaction of this.
#[derive(Debug, Clone)]
pub struct Login {
    device_id: Option<u64>,
}

impl Login {
    pub fn of(session: &Session) -> Self {
        Self {
            device_id: current(session),
        }
    }

    /// For someone on the phone, and for tests, which act as someone without a device.
    pub(crate) const fn without_device() -> Self {
        Self { device_id: None }
    }

    pub(crate) const fn on(device_id: u64) -> Self {
        Self {
            device_id: Some(device_id),
        }
    }

    pub const fn device_id(&self) -> Option<u64> {
        self.device_id
    }

    pub async fn counts(&self) -> laravel::Result<bool> {
        match self.device_id {
            Some(id) => Device::query().filter(Device::id.eq(id)).exists().await,
            None => Ok(true),
        }
    }

    pub async fn ensure(&self) -> laravel::Result<()> {
        laravel::abort_unless(self.counts().await?, 401)
    }

    /// Save something under the same lock that logging out takes, and only if they're still logged in.
    pub async fn transaction<T>(&self, save: impl AsyncFnOnce() -> laravel::Result<T>) -> laravel::Result<T> {
        db::transaction(async |_tx| {
            self.ensure().await?;
            // On the heap, because what an action saves is large, and it all adds up on the stack...
            Box::pin(save()).await
        })
        .await
    }
}

fn replaced(cookie: &str) -> String {
    format!("replaced-device:{cookie}")
}

/// Whether someone may still be logged in on the device their session is on. If so, it was just seen.
pub async fn still_counts(user: &User, session: &Session, browser: &Browser) -> laravel::Result<bool> {
    let Some(id) = current(session) else {
        return Ok(true);
    };
    let device = Device::find(id).await?.filter(|device| device.user_id == user.id);
    let Some(device) = device else {
        return Ok(false);
    };

    see(device, browser).await?;

    Ok(true)
}

/// An old session may come back beside newer cookies, in an answer that was late. Forget who it's for, so
/// those cookies decide, instead of all of them ending with it.
pub async fn leave_old_session(session: &Session, browser: &Browser) -> laravel::Result<()> {
    let (Some(id), Some(token)) = (current(session), &browser.token) else {
        return Ok(());
    };
    let known = Device::query()
        .filter(Device::token_hash.eq(hash(token)))
        .first()
        .await?;

    if known.is_some_and(|known| known.id != id) && Device::find(id).await?.is_none() {
        session.forget(HELD);
        session.forget(LOGGED_IN);
    }

    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Came {
    /// They showed who they are just now.
    LoggingIn,
    /// Their browser says so, with what it kept.
    Remembered,
}

/// Write down that someone is logged in with this browser. Returns the cookie it gets if it's new, or
/// nothing if they can't be: they logged out everywhere in the meantime, or have too many already.
pub async fn meet(
    user: &User,
    session: &Session,
    browser: &Browser,
    came: Came,
) -> laravel::Result<Option<Option<Cookie>>> {
    let now = laravel::now().timestamp();

    if let Some(token) = &browser.token
        && let Some(device) = Device::query()
            .filter(Device::token_hash.eq(hash(token)))
            .filter(Device::user_id.eq(user.id))
            .first()
            .await?
    {
        session.put(HELD, device.id);
        see(device, browser).await?;

        if came == Came::LoggingIn {
            audit::by(user, Did::LoggedIn).save().await?;
        }

        return Ok(Some(None));
    }

    let token = laravel::str::random(TOKEN_CHARS);
    let (met, pushed_out) = db::transaction(async |_tx| {
        // Its login may be from before they logged out everywhere, a moment ago...
        let remembered = User::find(user.id).await?.map(|user| user.remember_token);
        let is_late = match (&user.remember_token, &remembered) {
            (Some(then), Some(Some(now))) => then.as_str() != now.as_str(),
            (_, remembered) => remembered.is_none(),
        };

        if is_late {
            return Ok((None, 0));
        }
        if came == Came::Remembered
            && let Some(device) = met_just_now(user.id, browser, now).await?
        {
            return Ok((Some((device, false)), 0));
        }

        let Some(pushed_out) = make_room(user.id, now, came).await? else {
            return Ok((None, 0));
        };
        let device = create!(Device {
            user_id: user.id,
            token_hash: hash(&token),
            user_agent: &browser.agent,
            remember_hash: browser.remember_hash.clone(),
            is_remembered: came == Came::Remembered,
            last_seen_at: now,
        })
        .await?;

        if came == Came::LoggingIn {
            audit::by(user, Did::LoggedIn).save().await?;
        }

        Ok((Some((device, true)), pushed_out))
    })
    .await?;

    if pushed_out > 0 {
        tell(user).await?;
    }

    let Some((device, is_new)) = met else {
        return Ok(None);
    };

    session.put(HELD, device.id);

    if !is_new {
        return Ok(Some(None));
    }

    // Whoever has the list open sees at once that someone logged in...
    laravel::resolve::<Feed>().await?.person_changed(user);

    Ok(Some(Some(Cookie::new(COOKIE, token).forever())))
}

/// The device a browser without its cookie got a moment ago. One from before there were devices sends
/// several requests at once, and only the first is new. One that someone just logged in with is never
/// that, or a copied cookie could hide there.
async fn met_just_now(user_id: u64, browser: &Browser, now: Timestamp) -> laravel::Result<Option<Device>> {
    let Some(remember_hash) = browser.remember_hash.as_ref().filter(|_| browser.token.is_none()) else {
        return Ok(None);
    };

    Device::query()
        .filter(Device::user_id.eq(user_id))
        .filter(Device::remember_hash.eq(remember_hash))
        .filter(Device::user_agent.eq(&browser.agent))
        .filter(Device::is_remembered.eq(true))
        .filter(Device::created_at.gt(now - TOGETHER_SECONDS.seconds()))
        .order_by(Device::id.desc())
        .first()
        .await
}

/// Forget browsers that would no longer log in, and more of them if it's too many. A script that logs in
/// again and again would add one each time. Returns how many were logged out for that, or nothing if
/// there's no room: a copied cookie could push out whoever wants to end it.
async fn make_room(user_id: u64, now: Timestamp, came: Came) -> laravel::Result<Option<u64>> {
    Device::query()
        .filter(Device::user_id.eq(user_id))
        .filter(Device::last_seen_at.le(now - (REMEMBERED_DAYS * 24).hours()))
        .delete()
        .await?;

    if came == Came::Remembered {
        let count = Device::query().filter(Device::user_id.eq(user_id)).count().await?;

        return Ok((count < MAX).then_some(0));
    }

    let kept = MAX - 1;
    let pushed_out = db::query!(
        "DELETE FROM devices WHERE user_id = {user_id} AND id NOT IN (
            SELECT id FROM devices WHERE user_id = {user_id} ORDER BY last_seen_at DESC, id DESC LIMIT {kept}
        )"
    )
    .delete()
    .await?;

    Ok(Some(pushed_out))
}

async fn see(mut device: Device, browser: &Browser) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    let is_same = device.user_agent == browser.agent && device.remember_hash == browser.remember_hash;

    if is_same && device.last_seen_at + SEEN_MINUTES.minutes() > now {
        return Ok(());
    }

    update!(device {
        user_agent: &browser.agent,
        remember_hash: browser.remember_hash.clone(),
        last_seen_at: now,
    })
    .await
}

#[derive(Serialize)]
pub struct Card {
    id: u64,
    user_agent: String,
    last_seen_at: Timestamp,
    created_at: Timestamp,
}

/// Every browser that's still logged in as this person, or would be again by itself.
pub async fn cards(user: &User) -> laravel::Result<Vec<Card>> {
    let config = laravel::config();
    let now = laravel::now().timestamp();
    let session = i64::try_from(config.session.lifetime.as_secs())? + SEEN_MINUTES * 60;
    let remembers = user.remember_token.as_ref().map(|token| hash(token.as_str()));

    Ok(Device::query()
        .filter(Device::user_id.eq(user.id))
        .order_by(Device::last_seen_at.desc())
        .get()
        .await?
        .into_iter()
        .filter(|device| {
            device.last_seen_at > now - session.seconds() || (remembers.is_some() && device.remember_hash == remembers)
        })
        .map(|device| Card {
            id: device.id,
            user_agent: device.user_agent,
            last_seen_at: device.last_seen_at,
            created_at: device.created_at,
        })
        .collect())
}

/// This browser is about to log out.
pub async fn leave(user: &User, session: &Session) -> laravel::Result<()> {
    if let Some(id) = current(session) {
        Device::query()
            .filter(Device::id.eq(id))
            .filter(Device::user_id.eq(user.id))
            .delete()
            .await?;
        tell(user).await?;
    }

    Ok(())
}

/// End every login of this person, and what those browsers have open. Log the user it returns in again,
/// which makes this browser a new device. Otherwise whoever copied its cookies would stay. A new
/// password is saved with it, all or nothing.
///
/// `kept_push` is the only browser that still gets their notifications.
pub async fn end_others(
    user: &User,
    session: &Session,
    confirmation: &Confirmation,
    password: Option<PasswordHash>,
    kept_push: Option<u64>,
) -> laravel::Result<User> {
    let (user_id, session_id) = (user.id, session.id());
    let now = laravel::now().timestamp();
    // The setting first: if it changes in between, either the device or the mark says so...
    let setting = sso::current().await?;
    let proved_at = proved_at(session).await?;

    // Before it counts, so no answer to these cookies can say otherwise after that...
    let cookie = match current(session) {
        Some(id) => Device::find(id).await?.map(|device| replaced(&device.token_hash)),
        None => None,
    };

    if let Some(cookie) = &cookie {
        cache::put(cookie, now.as_millisecond(), REPLACED_MINUTES.minutes()).await?;
    }

    let ended = confirmation
        .transaction(async || end_logins(user_id, &session_id, password, kept_push).await)
        .await;

    // Unless someone else ended this one just now, which still counts...
    if ended.is_err()
        && let Some(cookie) = &cookie
        && Login::of(session).counts().await?
    {
        cache::forget(cookie).await?;
    }

    let user = ended?;
    tell(&user).await?;
    session.forget(HELD);

    if let (Some(setting), Some(at)) = (setting, proved_at) {
        session.put(
            PROVED,
            Proof {
                at,
                with: setting.mark(),
            },
        );
    }

    Ok(user)
}

/// End every login of this person, for a command that no browser asked for.
pub async fn end_all(user: &User, password: PasswordHash) -> laravel::Result<()> {
    let user = db::transaction(async |_tx| end_logins(user.id, "", Some(password), None).await).await?;

    tell(&user).await
}

/// Do it in a transaction, and `tell` them after.
pub async fn end_logins(
    user_id: u64,
    kept_session: &str,
    password: Option<PasswordHash>,
    kept_push: Option<u64>,
) -> laravel::Result<User> {
    if let Some(password) = password {
        let mut user = User::find_or_fail(user_id).await?;
        update!(user {
            password: password,
            has_password: true,
        })
        .await?;
    }

    let now = laravel::now().timestamp();
    Device::query().filter(Device::user_id.eq(user_id)).delete().await?;
    // One from before there were devices would only be found when it's used next...
    db::query!("DELETE FROM sessions WHERE user_id = {user_id} AND id != {kept_session}")
        .delete()
        .await?;

    // Whoever has a lost phone would still read what nanos say...
    PushSubscription::query()
        .filter(PushSubscription::user_id.eq(user_id))
        .filter(PushSubscription::id.ne(kept_push.unwrap_or_default()))
        .delete()
        .await?;

    // With one of these, someone's Telegram account or address would be linked after all...
    TelegramCode::query()
        .filter(TelegramCode::user_id.eq(user_id))
        .delete()
        .await?;
    MailCode::query().filter(MailCode::user_id.eq(user_id)).delete().await?;
    ChatCode::query().filter(ChatCode::user_id.eq(user_id)).delete().await?;
    // ...or a computer connected.
    OwnComputerCode::query()
        .filter(OwnComputerCode::user_id.eq(user_id))
        .delete()
        .await?;

    let remember_token = laravel::str::random(60);
    db::query!(
        "UPDATE users SET remember_token = {remember_token}, logged_out_elsewhere_at = {now} WHERE id = {user_id}"
    )
    .update()
    .await?;

    User::find_or_fail(user_id).await
}

#[derive(Serialize, Deserialize)]
struct Proof {
    at: Timestamp,
    /// The setting's `mark`, because it counts for no other provider.
    with: String,
}

/// This session just came from single sign-on.
pub fn prove(session: &Session, setting: &SsoSetting) {
    let proof = Proof {
        at: laravel::now().timestamp(),
        with: setting.mark(),
    };
    session.put(PROVED, proof);
}

/// Save that with the device, so it still counts once the session is over.
pub async fn save_proof(session: &Session) -> laravel::Result<()> {
    let Some(proof) = session.get::<Proof>(PROVED) else {
        return Ok(());
    };
    let Some(id) = current(session) else {
        return Ok(());
    };

    db::transaction(async |_tx| {
        if sso::current()
            .await?
            .is_some_and(|setting| setting.mark() == proof.with)
        {
            Device::query()
                .filter(Device::id.eq(id))
                .update()
                .sso_at(proof.at)
                .await?;
        }

        Ok(())
    })
    .await?;
    session.forget(PROVED);

    Ok(())
}

async fn proved_at(session: &Session) -> laravel::Result<Option<Timestamp>> {
    let device = match current(session) {
        Some(id) => Device::find(id).await?,
        None => None,
    };

    Ok(device.and_then(|device| device.sso_at))
}

/// Whether someone logged in here with single sign-on, not too long ago.
pub async fn is_proved(session: &Session) -> laravel::Result<bool> {
    Ok(proved_at(session).await?.is_some_and(|at| at > oldest_proof()))
}

/// The end of the time a login with single sign-on counts.
fn oldest_proof() -> Timestamp {
    laravel::now().timestamp() - (SSO_DAYS * 24).hours()
}

/// The devices of someone that hear about their nanos: where they're logged in, and lately at the
/// provider if they have to.
pub async fn that_hear(user_id: u64) -> laravel::Result<Hearing> {
    let is_required = sso::required().await?.is_some();
    let oldest = oldest_proof();
    let devices = Device::query().filter(Device::user_id.eq(user_id)).get().await?;

    Ok(Hearing {
        is_required,
        devices: devices
            .iter()
            .filter(|device| !is_required || device.sso_at.is_some_and(|at| at > oldest))
            .map(|device| device.id)
            .collect(),
    })
}

pub struct Hearing {
    is_required: bool,
    devices: BTreeSet<u64>,
}

impl Hearing {
    /// Nobody knows which device one from before there were any is on.
    pub fn has(&self, device_id: Option<u64>) -> bool {
        device_id.map_or(!self.is_required, |id| self.devices.contains(&id))
    }
}

/// The notifications this browser gets belong to the device it is now.
pub async fn move_push(session: &Session, user: &User, push: u64) -> laravel::Result<()> {
    PushSubscription::query()
        .filter(PushSubscription::id.eq(push))
        .filter(PushSubscription::user_id.eq(user.id))
        .update()
        .device_id(current(session))
        .await?;

    Ok(())
}

/// What this person showed with the provider was with another account there. It goes on counting for `kept`.
pub async fn forget_sso_of(user: &User, kept: Option<u64>) -> laravel::Result<()> {
    Device::query()
        .filter(Device::user_id.eq(user.id))
        .filter(Device::id.ne(kept.unwrap_or_default()))
        .update()
        .sso_at(None::<Timestamp>)
        .await?;

    Ok(())
}

/// What anyone showed with the provider doesn't count for the next one.
pub async fn forget_sso() -> laravel::Result<()> {
    Device::query().update().sso_at(None::<Timestamp>).await?;

    Ok(())
}

/// Log out everyone who didn't come with single sign-on.
pub async fn end_without_sso() -> laravel::Result<()> {
    let oldest = oldest_proof();
    let ended = Device::query()
        .get()
        .await?
        .into_iter()
        .filter(|device| device.sso_at.is_none_or(|at| at <= oldest));
    let mut people = BTreeSet::new();

    for device in ended {
        people.insert(device.user_id);
        device.delete().await?;
    }

    for user in User::query().filter(User::id.is_in(people)).get().await? {
        tell(&user).await?;
    }

    Ok(())
}

pub async fn tell(user: &User) -> laravel::Result<()> {
    laravel::resolve::<Feed>()
        .await?
        .publish(Audience::Person(user.into()), FeedEvent::LoggedOut);

    Ok(())
}

/// How long something stays open at most for someone whom a command on the server logged out. That runs
/// beside this process, which hears nothing of it.
const LOOK_EVERY: Duration = Duration::from_secs(10);

/// Wait until someone isn't logged in on a device any more, for what stays open. Without a device,
/// there's nothing to wait for.
pub async fn until_logged_out(person: impl Into<Person>, device_id: Option<u64>) -> laravel::Result<()> {
    let Some(id) = device_id else {
        return std::future::pending().await;
    };
    let audience = Audience::Person(person.into());
    let mut events = laravel::resolve::<Feed>().await?.subscribe();

    // After subscribing, in case it was just before...
    while let Some(device) = Device::find(id).await? {
        let heard = async {
            loop {
                match events.recv().await {
                    Ok(heard) if heard.audience == audience && matches!(heard.event, FeedEvent::LoggedOut) => break,
                    Ok(_) => {}
                    Err(RecvError::Lagged(_)) => break,
                    Err(RecvError::Closed) => std::future::pending().await,
                }
            }
        };

        if sso::required().await?.is_some() && device.sso_at.is_none_or(|at| at <= oldest_proof()) {
            break;
        }

        let _ = timeout(LOOK_EVERY, heard).await;
    }

    Ok(())
}
