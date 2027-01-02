//! When keys and sign-ins end: what's known about that, what happens once one has, and who hears about it.
//!
//! Only a provider that turns a key down ends it, at once if it says so clearly, or else when that goes on. A date
//! alone never does, because it may be typed or wrong.
//!
//! Whoever calls this boxes it, because telling someone goes deep and a call is often far down the stack already.

use laravel::model::update;
use laravel::time::civil::Date;
use laravel::time::{SignedDuration, Span, Timestamp, ToSpan};
use laravel::{cache, db};
use serde::Serialize;

use crate::actions::{chatgpt, connections, github_access, models, notices, work_history};
use crate::ai::chosen_model;
use crate::models::{McpServer, ModelConnection, Person, Provider, Routine, SignIn, User};
use crate::services::feed::Feed;
use crate::services::github::{self, Trouble};
use crate::services::mcp::Failure;
use crate::services::providers::{Ends, KeyTrouble};

/// How long before the end someone hears about it.
const SOON: SignedDuration = SignedDuration::from_hours(7 * 24);

/// How long a sign-in may go unused until it's renewed, or it could run out. Services give them a week or more.
const UNUSED: SignedDuration = SignedDuration::from_hours(3 * 24);

/// After how many failures in a row someone hears that a key may not work any more.
const TELL_AFTER: u32 = 3;

/// After how many, and how long, nothing uses it any more. A busy nano fails ten times within minutes, and its owner
/// should get to fix it.
const STOP_AFTER: u32 = 10;
const STOP_AFTER_TIME: SignedDuration = SignedDuration::from_hours(24);

/// When something ends, as its owner sees it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct End {
    /// A day by its owner's clock, such as `2027-03-01`.
    on: String,
    /// Whether they typed it themselves.
    typed: bool,
    soon: bool,
}

impl End {
    pub fn of(user: &User, at: Option<Timestamp>, typed: bool) -> Option<Self> {
        at.map(|at| Self {
            on: at.to_zoned_datetime(user.zone()).date().to_string(),
            typed,
            soon: at <= laravel::now().timestamp() + SOON,
        })
    }
}

/// A day someone typed, which lasts until it's over where they are.
pub fn read_day(user: &User, day: Option<&str>) -> Result<Ends, &'static str> {
    let Some(day) = day.map(str::trim).filter(|day| !day.is_empty()) else {
        return Ok(Ends::default());
    };
    let at = day
        .parse::<Date>()
        .ok()
        .and_then(|day| user.zone().to_timestamp(day.at(23, 59, 0, 0)).ok())
        .ok_or("Enter a day, or leave this empty.")?;

    if at < laravel::now().timestamp() {
        return Err("That day is over. Enter the one on which the new key ends.");
    }

    Ok(Ends {
        at: Some(at),
        typed: true,
    })
}

/// A provider turned this key down, so nothing uses it until it's replaced or works in a test. What's known about
/// another version says nothing about the key that's there now. Whoever tries it out sees what came of that, so they
/// needn't be told.
pub async fn refused(connection_id: u64, version: &str, is_told: bool) -> laravel::Result<()> {
    let ended = db::transaction(async |_tx| end(connection_id, version, is_told).await).await?;

    if let Some(connection) = ended {
        laravel::resolve::<Feed>().await?.person_changed(&connection);
    }

    Ok(())
}

/// The same, as part of a transaction that saves more. Returns the connection if this is what ended it.
pub(super) async fn end(connection_id: u64, version: &str, is_told: bool) -> laravel::Result<Option<ModelConnection>> {
    let changed = ModelConnection::query()
        .filter(ModelConnection::id.eq(connection_id))
        .filter(ModelConnection::version.eq(version))
        .filter(ModelConnection::refused_at.is_null())
        .update()
        .refused_at(Some(laravel::now().timestamp()))
        .await?;

    if changed == 0 {
        return Ok(None);
    }

    let connection = ModelConnection::find_or_fail(connection_id).await?;

    if is_told {
        let user = User::find_or_fail(connection.user_id).await?;
        let goes_on = has_backup(&user, connection.id).await?;
        let has_routines = has_routines(&user).await?;

        notices::key_ended(&user, &connection, goes_on, has_routines).await?;
    }

    Ok(Some(connection))
}

/// Whether someone's backup model can take over from this connection.
async fn has_backup(user: &User, instead_of: u64) -> laravel::Result<bool> {
    let Some(id) = user.backup_connection_id.filter(|id| *id != instead_of) else {
        return Ok(false);
    };

    ModelConnection::query()
        .filter(ModelConnection::id.eq(id))
        .filter(ModelConnection::refused_at.is_null())
        .exists()
        .await
}

/// A request with this key failed. What goes wrong here never gets in the way of whoever asked.
pub async fn failed(connection_id: u64, version: &str, trouble: KeyTrouble) {
    let saved = match trouble {
        KeyTrouble::None => Ok(()),
        KeyTrouble::Unsure => failed_again(connection_id, version).await,
        KeyTrouble::Refused => refused(connection_id, version, true).await,
    };

    if let Err(error) = saved {
        laravel::report(error);
    }
}

async fn failed_again(connection_id: u64, version: &str) -> laravel::Result<()> {
    let connection = db::transaction(async |_tx| {
        let Some(mut connection) = ModelConnection::query()
            .filter(ModelConnection::id.eq(connection_id))
            .filter(ModelConnection::version.eq(version))
            .filter(ModelConnection::refused_at.is_null())
            .first()
            .await?
        else {
            return Ok(None);
        };
        let streak = Streak::after(connection.key_failures, connection.failing_since);

        update!(connection {
            key_failures: streak.failures,
            failing_since: Some(streak.since),
        })
        .await?;

        if streak.is_over() {
            return end(connection_id, version, true).await;
        }

        if streak.failures == TELL_AFTER && is_first_this_week(version).await? {
            let user = User::find_or_fail(connection.user_id).await?;
            let name = models::label(&connection);

            notices::keeps_failing(&user, &format!("{name} key"), &name, models::PROVIDERS).await?;
        }

        Ok((streak.failures == TELL_AFTER).then_some(connection))
    })
    .await?;

    if let Some(connection) = connection {
        laravel::resolve::<Feed>().await?.person_changed(&connection);
    }

    Ok(())
}

/// A key did what it's for, so whatever failed before wasn't the key.
pub async fn worked(connection_id: u64, version: &str) {
    let saved = async {
        let changed = ModelConnection::query()
            .filter(ModelConnection::id.eq(connection_id))
            .filter(ModelConnection::version.eq(version))
            .filter(ModelConnection::key_failures.gt(0_u32))
            .update()
            .key_failures(0_u32)
            .failing_since(None::<Timestamp>)
            .await?;

        if changed > 0
            && let Some(connection) = ModelConnection::find(connection_id).await?
        {
            laravel::resolve::<Feed>().await?.person_changed(&connection);
        }

        Ok::<_, laravel::Error>(())
    };

    if let Err(error) = saved.await {
        laravel::report(error);
    }
}

/// An app didn't let a key do something, or said that it's no good.
pub async fn app_failed(server: &McpServer) -> laravel::Result<()> {
    if !has_key(server) {
        return Ok(());
    }

    let is_shown = db::transaction(async |_tx| {
        let Some(mut server) = McpServer::query()
            .filter(McpServer::id.eq(server.id))
            .filter(McpServer::version.eq(&server.version))
            .filter(McpServer::needs_sign_in.eq(false))
            .first()
            .await?
        else {
            return Ok(false);
        };
        let streak = Streak::after(server.key_failures, server.failing_since);

        update!(server {
            key_failures: streak.failures,
            failing_since: Some(streak.since),
        })
        .await?;

        if streak.is_over() {
            let problem = format!("{} kept turning this key down.", server.name);
            update!(server {
                needs_sign_in: true,
                problem: Some(problem),
            })
            .await?;
            sign_in_ended(&server).await?;

            return Ok(true);
        }

        if streak.failures == TELL_AFTER && is_first_this_week(&server.version).await? {
            let user = User::find_or_fail(server.user_id).await?;
            let path = format!("/settings/connections/{}", server.id);

            notices::keeps_failing(&user, &format!("key for {}", server.name), &server.name, &path).await?;
        }

        Ok(streak.failures == TELL_AFTER)
    })
    .await?;

    if is_shown {
        connections::tell(server).await?;
    }

    Ok(())
}

/// An app did what a nano asked. That it lets someone in says less, because many only look at the key later.
pub async fn app_worked(server: &McpServer) -> laravel::Result<()> {
    if !has_key(server) {
        return Ok(());
    }

    let changed = McpServer::query()
        .filter(McpServer::id.eq(server.id))
        .filter(McpServer::version.eq(&server.version))
        .filter(McpServer::key_failures.gt(0_u32))
        .update()
        .key_failures(0_u32)
        .failing_since(None::<Timestamp>)
        .await?;

    if changed > 0 {
        connections::tell(server).await?;
    }

    Ok(())
}

pub fn has_key(server: &McpServer) -> bool {
    matches!(server.sign_in, SignIn::Token | SignIn::Header)
}

/// Whether someone should look at a key, because it only fails.
pub fn is_failing(failures: u32) -> bool {
    failures >= TELL_AFTER
}

/// Failures with nothing that worked in between.
struct Streak {
    failures: u32,
    since: Timestamp,
}

impl Streak {
    fn after(failures: u32, since: Option<Timestamp>) -> Self {
        Self {
            failures: failures.saturating_add(1),
            since: since.unwrap_or_else(|| laravel::now().timestamp()),
        }
    }

    fn is_over(&self) -> bool {
        self.failures >= STOP_AFTER && self.since <= laravel::now().timestamp() - STOP_AFTER_TIME
    }
}

/// An app doesn't let someone in any more. Call it in the transaction that saves that.
pub async fn sign_in_ended(server: &McpServer) -> laravel::Result<()> {
    let user = User::find_or_fail(server.user_id).await?;

    notices::sign_in_ended(&user, server, has_routines(&user).await?).await
}

/// Whether anything of theirs starts by itself, and so may fail while they aren't looking.
async fn has_routines(user: &User) -> laravel::Result<bool> {
    Ok(Routine::query()
        .filter(Routine::user_id.eq(user.id))
        .filter(Routine::active.eq(true))
        .count()
        .await?
        > 0)
}

/// The pages in Settings where something has to be replaced.
pub async fn to_replace(user: &User) -> laravel::Result<Vec<&'static str>> {
    let mut pages = Vec::new();
    let keys = ModelConnection::query()
        .filter(ModelConnection::user_id.eq(user.id))
        .filter(ModelConnection::refused_at.is_not_null())
        .count()
        .await?;

    if keys > 0 {
        pages.push("/settings/models");
    }

    let servers = McpServer::query()
        .filter(McpServer::user_id.eq(user.id))
        .filter(McpServer::needs_sign_in.eq(true))
        .get()
        .await?;

    for server in servers {
        let page = if work_history::is_at(&server).await? {
            "/settings/history"
        } else {
            "/settings/connections"
        };

        if !pages.contains(&page) {
            pages.push(page);
        }
    }

    Ok(pages)
}

/// Start over with when an app's new token ends: as the service says, or else as its owner does.
pub async fn begin(server: &McpServer, typed: Ends) -> laravel::Result<()> {
    keep(server, typed).await?;

    // Again, because GitHub's answer is about what was just saved...
    if github_access::is_possible(server)
        && let Some(server) = McpServer::find(server.id).await?
    {
        ask_github(&server).await?;
    }

    Ok(())
}

async fn keep(server: &McpServer, ends: Ends) -> laravel::Result<()> {
    let changed = McpServer::query()
        .filter(McpServer::id.eq(server.id))
        .filter(McpServer::version.eq(&server.version))
        .update()
        .expires_at(ends.at)
        .expires_typed(ends.typed)
        .told_soon(server.told_soon && ends.is_at(server.expires_at))
        .await?;

    if changed > 0 && !ends.is_at(server.expires_at) {
        connections::tell(server).await?;
    }

    Ok(())
}

/// Ask GitHub about a token, which also shows whether it still works.
async fn ask_github(server: &McpServer) -> laravel::Result<()> {
    let Some(token) = github_access::read_token(server, server.into()).await? else {
        return Ok(());
    };

    match github::ends(&token).await {
        Ok(Some(at)) => {
            keep(
                server,
                Ends {
                    at: Some(at),
                    typed: false,
                },
            )
            .await
        }
        // It says nothing about one that lasts for good. Someone may have typed something all the same...
        Ok(None) if server.expires_at.is_some() && !server.expires_typed => keep(server, Ends::default()).await,
        Err(Trouble::Refused) => connections::record(server, Err(Failure::NeedsSignIn)).await,
        Ok(None) | Err(_) => Ok(()),
    }
}

/// Look at every key and sign-in now and then, also at those nothing uses. What goes wrong with one says nothing
/// about the next.
pub async fn look() -> laravel::Result<()> {
    for connection in ModelConnection::query()
        .filter(ModelConnection::refused_at.is_null())
        .get()
        .await?
    {
        if let Err(error) = look_at_key(&connection).await {
            laravel::report(error);
        }
    }

    for server in McpServer::query()
        .filter(McpServer::needs_sign_in.eq(false))
        .get()
        .await?
    {
        if let Err(error) = look_at_app(&server).await {
            laravel::report(error);
        }
    }

    Ok(())
}

async fn look_at_key(connection: &ModelConnection) -> laravel::Result<()> {
    let now = laravel::now().timestamp();

    if connection.provider == Provider::ChatGpt {
        // Renewed only if it has to be, which also finds out whether it has ended...
        if connection.checked && connection.updated_at < now - UNUSED {
            chatgpt::token(connection.id).await?.ok();
        }

        return Ok(());
    }

    let is_over = connection.expires_at.is_some_and(|at| at <= now);

    // OpenRouter says when a key ends, and that can change. The others are only asked once it should have...
    if (is_over || connection.provider == Provider::OpenRouter)
        && is_first_today(&connection.version).await?
        && let Ok(access) = chosen_model::access(connection).await?
    {
        match access.ends().await {
            Ok(Some(ends)) => keep_for_key(connection, ends).await?,
            Ok(None) => {}
            Err(refusal) if refusal.refuses_key => return refused(connection.id, &connection.version, true).await,
            Err(_) => {}
        }
    }

    db::transaction(async |_tx| {
        let Some(connection) = ModelConnection::find(connection.id).await? else {
            return Ok(());
        };

        if connection.refused_at.is_some() || !is_due(connection.expires_at, connection.told_soon) {
            return Ok(());
        }

        ModelConnection::query()
            .filter(ModelConnection::id.eq(connection.id))
            .update()
            .told_soon(true)
            .await?;

        let user = User::find_or_fail(connection.user_id).await?;
        let name = format!("{} key", models::label(&connection));

        notices::ends_soon(&user, &name, connection.expires_at, models::PROVIDERS).await
    })
    .await
}

async fn keep_for_key(connection: &ModelConnection, ends: Ends) -> laravel::Result<()> {
    if ends.is_at(connection.expires_at) || (ends.at.is_none() && connection.expires_typed) {
        return Ok(());
    }

    ModelConnection::query()
        .filter(ModelConnection::id.eq(connection.id))
        .filter(ModelConnection::version.eq(&connection.version))
        .update()
        .expires_at(ends.at)
        .expires_typed(ends.typed)
        .told_soon(false)
        .await?;
    laravel::resolve::<Feed>().await?.person_changed(connection);

    Ok(())
}

async fn look_at_app(server: &McpServer) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    let used_at = server.checked_at.unwrap_or(server.created_at);

    // Connecting renews it, and remembers if it has ended...
    if server.sign_in == SignIn::Oauth && used_at < now - UNUSED {
        connections::check(server).await?.ok();

        return Ok(());
    }

    if github_access::is_possible(server) {
        if is_first_today(&server.version).await? {
            ask_github(server).await?;
        }
    } else if server.expires_at.is_some_and(|at| at <= now) && is_first_today(&server.version).await? {
        connections::check(server).await?.ok();
    }

    db::transaction(async |_tx| {
        let Some(server) = McpServer::find(server.id).await? else {
            return Ok(());
        };

        if server.needs_sign_in || !is_due(server.expires_at, server.told_soon) {
            return Ok(());
        }

        McpServer::query()
            .filter(McpServer::id.eq(server.id))
            .update()
            .told_soon(true)
            .await?;

        let user = User::find_or_fail(Person::from(&server).id()).await?;
        let name = format!("key for {}", server.name);
        let path = format!("/settings/connections/{}", server.id);

        notices::ends_soon(&user, &name, server.expires_at, &path).await
    })
    .await
}

/// Whether it's time to say that something ends, and nobody did. Once the day is over, only its provider knows.
fn is_due(at: Option<Timestamp>, told: bool) -> bool {
    let now = laravel::now().timestamp();

    !told && at.is_some_and(|at| at > now && at <= now + SOON)
}

/// Each key is only asked about once a day. A new one starts over.
async fn is_first_today(version: &str) -> laravel::Result<bool> {
    is_first(format!("looked-at-key-{version}"), 1.day()).await
}

/// One that works on and off shouldn't be in the news each time.
async fn is_first_this_week(version: &str) -> laravel::Result<bool> {
    is_first(format!("told-of-failing-key-{version}"), 7.days()).await
}

async fn is_first(key: String, within: Span) -> laravel::Result<bool> {
    if cache::get::<bool>(&key).await?.is_some() {
        return Ok(false);
    }

    cache::put(&key, &true, within).await?;

    Ok(true)
}
