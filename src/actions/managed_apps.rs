//! Apps that people connect through Composio, if whoever runs the install entered a key for it.

use laravel::crypt::{decrypt_string, encrypt_string};
use laravel::db;
use laravel::model::{create, update};
use laravel::session::Session;
use laravel::task;
use serde::{Deserialize, Serialize};

use crate::actions::devices::Login;
use crate::actions::sign_ins::Purpose;
use crate::actions::{connection_names, connections};
use crate::models::{ComposioSetting, McpServer, Person, SignIn, User};
use crate::services::apps;
use crate::services::composio::{Composio, Holder, KEY_HEADER, ManagedApp, Trouble};
use crate::services::mcp::{Credential, Failure};

const SESSION_KEY: &str = "managed_sign_in";
pub const CALLBACK_PATH: &str = "/settings/composio/callback";

/// How long someone may take on the pages in between.
const MAX_SECONDS: i64 = 15 * 60;

const OFF: &str = "Composio is turned off here.";
const TURNED_OFF: &str = "Composio was turned off here, and this went through it.";
const TOO_LATE: &str = "That sign-in took too long or was replaced by another one. Start again.";
const NOT_DONE: &str = "Composio says the sign-in wasn’t finished. Start again.";

/// What the page shows about it.
#[derive(Serialize)]
pub struct Card {
    /// Whether this person can connect apps with it.
    on: bool,
    /// Only for whoever can change it.
    shared: bool,
    /// How many connections there are with it, of everyone. Only for whoever can change it.
    connections: u64,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Library {
    Apps { apps: Vec<ManagedApp> },
    Problem { problem: String },
}

/// A sign-in that's waiting for someone to come back, encrypted in their session.
#[derive(Serialize, Deserialize)]
struct Pending {
    user_id: u64,
    device_id: Option<u64>,
    state: String,
    expires_at: i64,
    holder: Holder,
    /// Where its tools are.
    address: String,
    purpose: Purpose,
}

/// A sign-in someone finished.
pub struct Finished {
    pub purpose: Purpose,
    pub holder: Holder,
    pub address: String,
}

/// One that didn't work out, and what it was for if that's known.
pub struct Failed {
    pub problem: String,
    pub purpose: Option<Purpose>,
}

pub async fn card(user: &User) -> laravel::Result<Card> {
    let manages = User::runs_install(user.id).await?;
    let setting = saved().await?;

    Ok(Card {
        on: setting.as_ref().is_some_and(|setting| manages || setting.shared),
        shared: manages && setting.is_some_and(|setting| setting.shared),
        connections: match manages {
            true => {
                McpServer::query()
                    .filter(McpServer::sign_in.eq(SignIn::Managed))
                    .count()
                    .await?
            }
            false => 0,
        },
    })
}

async fn saved() -> laravel::Result<Option<ComposioSetting>> {
    ComposioSetting::query()
        .order_by(ComposioSetting::id.asc())
        .first()
        .await
}

/// The key, if this person may use it.
async fn key_for(user_id: u64) -> laravel::Result<Option<String>> {
    let Some(setting) = saved().await? else {
        return Ok(None);
    };

    if !setting.shared && !User::runs_install(user_id).await? {
        return Ok(None);
    }

    // Unreadable after `APP_KEY` changes...
    Ok(decrypt_string(&setting.encrypted_key).ok())
}

/// Whether this person can connect apps with it.
pub async fn is_on_for(user_id: u64) -> laravel::Result<bool> {
    Ok(key_for(user_id).await?.is_some())
}

/// Turn it on, enter another key, or choose who may use it. Without a key, it keeps the one it has.
pub async fn choose(login: &Login, key: Option<&str>, shared: bool) -> laravel::Result<Result<(), String>> {
    let encrypted = match key.map(str::trim).filter(|key| !key.is_empty()) {
        Some(key) => {
            if key.len() < 8 || !key.chars().all(|c| c.is_ascii_graphic()) {
                return Ok(Err("That doesn’t look like a key. Copy all of it.".to_owned()));
            }

            if let Err(trouble) = laravel::resolve::<Composio>().await?.check(key).await {
                return Ok(Err(trouble.explain()));
            }

            Some(encrypt_string(key)?)
        }
        None => None,
    };

    login
        .transaction(async || {
            match (saved().await?, encrypted) {
                (Some(mut setting), Some(encrypted)) => {
                    update!(setting {
                        encrypted_key: encrypted,
                        shared: shared
                    })
                    .await?;
                }
                (Some(mut setting), None) => update!(setting { shared: shared }).await?,
                (None, Some(encrypted)) => {
                    create!(ComposioSetting {
                        encrypted_key: encrypted,
                        shared: shared,
                    })
                    .await?;
                }
                (None, None) => return Ok(Err("Enter a key to turn it on.".to_owned())),
            }

            Ok(Ok(()))
        })
        .await
}

/// Turn it off for everyone. The sign-ins end at Composio too, as long as there's a key to do that with.
pub async fn turn_off() -> laravel::Result<()> {
    let (key, servers) = db::transaction(async |_tx| {
        let Some(setting) = saved().await? else {
            return Ok((None, Vec::new()));
        };
        let servers = McpServer::query()
            .filter(McpServer::sign_in.eq(SignIn::Managed))
            .get()
            .await?;
        // What they were for stays, so that signing in again is enough once it's back on...
        McpServer::query()
            .filter(McpServer::sign_in.eq(SignIn::Managed))
            .update()
            .version(laravel::str::uuid7().to_string())
            .needs_sign_in(true)
            .problem(Some(TURNED_OFF.to_owned()))
            .await?;

        ComposioSetting::query().delete().await?;

        Ok((decrypt_string(&setting.encrypted_key).ok(), servers))
    })
    .await?;

    if let Some(key) = key {
        end_all(key, servers.iter().filter_map(read_holder).collect()).await?;
    }

    for server in &servers {
        connections::tell(Person::from(server)).await?;
    }

    Ok(())
}

/// Everything to connect with it. All of it comes at once, so what someone looks for there stays here.
pub async fn library(user_id: u64) -> laravel::Result<Library> {
    let Some(key) = key_for(user_id).await? else {
        return Ok(Library::Problem {
            problem: OFF.to_owned(),
        });
    };

    Ok(match laravel::resolve::<Composio>().await?.apps(&key).await {
        Ok(apps) => Library::Apps { apps },
        Err(trouble) => Library::Problem {
            problem: trouble.explain(),
        },
    })
}

/// Get ready to sign in to an app, and return the page to send the browser to.
pub async fn begin(
    session: &Session,
    user_id: u64,
    app: &str,
    purpose: Purpose,
) -> laravel::Result<Result<String, String>> {
    let Some(key) = key_for(user_id).await? else {
        return Ok(Err(OFF.to_owned()));
    };

    // Nobody comes back from the one before any more...
    if let Some(before) = take_pending(session) {
        end_all(key.clone(), vec![before.holder]).await?;
    }

    let composio = laravel::resolve::<Composio>().await?;
    let (mut holder, address) = match composio.open(&key, app).await {
        Ok(opened) => opened,
        Err(trouble) => return Ok(Err(trouble.explain())),
    };
    let state = laravel::str::random(48);
    let callback = format!("{}{CALLBACK_PATH}?state={state}", laravel::config().app.url);
    let page = match composio.sign_in(&key, &mut holder, &callback).await {
        Ok(page) => page,
        Err(trouble) => {
            end_all(key, vec![holder]).await?;

            return Ok(Err(trouble.explain()));
        }
    };
    let pending = Pending {
        user_id,
        device_id: Login::of(session).device_id(),
        state,
        expires_at: laravel::now().timestamp().as_second() + MAX_SECONDS,
        holder,
        address,
        purpose,
    };
    session.put(SESSION_KEY, encrypt_string(&serde_json::to_string(&pending)?)?);

    Ok(Ok(page))
}

fn take_pending(session: &Session) -> Option<Pending> {
    let saved = session.get::<String>(SESSION_KEY)?;
    session.forget(SESSION_KEY);

    serde_json::from_str(&decrypt_string(&saved).ok()?).ok()
}

/// Finish the sign-in this session started. Whether it worked is what Composio says, and never the address
/// someone came back with.
pub async fn finish(session: &Session, user_id: u64, state: &str) -> laravel::Result<Result<Finished, Failed>> {
    let device_id = Login::of(session).device_id();
    let failed = |problem: &str, purpose| {
        Ok(Err(Failed {
            problem: problem.to_owned(),
            purpose,
        }))
    };
    let Some(pending) = take_pending(session) else {
        return failed(TOO_LATE, None);
    };
    let Some(key) = key_for(user_id).await? else {
        return failed(OFF, Some(pending.purpose));
    };
    let is_theirs = pending.state == state && pending.user_id == user_id && pending.device_id == device_id;
    let Pending {
        mut holder,
        address,
        purpose,
        expires_at,
        ..
    } = pending;

    if !is_theirs || expires_at < laravel::now().timestamp().as_second() {
        end_all(key, vec![holder]).await?;

        return failed(TOO_LATE, is_theirs.then_some(purpose));
    }

    let problem = match laravel::resolve::<Composio>().await?.wait_for(&key, &mut holder).await {
        Ok(true) => {
            return Ok(Ok(Finished {
                purpose,
                holder,
                address,
            }));
        }
        Ok(false) => NOT_DONE.to_owned(),
        Err(trouble) => trouble.explain(),
    };
    end_all(key, vec![holder]).await?;

    failed(&problem, Some(purpose))
}

pub fn write_holder(holder: &Holder) -> laravel::Result<String> {
    Ok(serde_json::to_string(holder)?)
}

fn read_holder(server: &McpServer) -> Option<Holder> {
    if server.sign_in != SignIn::Managed {
        return None;
    }

    serde_json::from_str(&decrypt_string(server.encrypted_secret.as_deref()?).ok()?).ok()
}

/// Which app a connection is for, also once its sign-in ended.
pub fn app_of(server: &McpServer) -> Option<String> {
    read_holder(server).map(|holder| holder.app)
}

/// The connections through Composio to an app that's also connected directly, each after the direct one.
pub fn connected_twice<'a>(servers: &[&'a McpServer]) -> Vec<(&'a McpServer, &'a McpServer)> {
    let direct = servers
        .iter()
        .filter_map(|server| apps::at(&server.address).map(|app| (*server, app)));

    direct
        .flat_map(|(direct, app)| {
            servers
                .iter()
                .filter(move |server| app_of(server).is_some_and(|slug| apps::is_same(&slug, app.id)))
                .map(move |managed| (direct, *managed))
        })
        .collect()
}

/// What to send with a connection's calls.
pub async fn credential(server: &McpServer) -> laravel::Result<Result<Credential, Failure>> {
    Ok(
        match (
            credential_at(server.user_id, &server.address).await?,
            read_holder(server),
        ) {
            (Credential::None, _) | (_, None) => Err(Failure::NeedsSignIn),
            (credential, Some(_)) => Ok(credential),
        },
    )
}

/// The key as it's sent to an address of Composio's. There's none for anyone else's, or for someone who may
/// not use it.
pub async fn credential_at(user_id: u64, address: &str) -> laravel::Result<Credential> {
    let key = key_for(user_id).await?;
    let may_get_it = laravel::resolve::<Composio>().await?.may_get_key(address);

    Ok(match key.filter(|_| may_get_it) {
        Some(key) => Credential::Header(KEY_HEADER.to_owned(), key),
        None => Credential::None,
    })
}

/// Whether a connection's sign-in ended at the app. Its tools are still listed then, and only fail.
pub async fn has_ended(server: &McpServer) -> laravel::Result<bool> {
    let (Some(key), Some(holder)) = (key_for(server.user_id).await?, read_holder(server)) else {
        return Ok(true);
    };

    Ok(
        match laravel::resolve::<Composio>().await?.account(&key, &holder).await {
            Ok(account) => account.is_none(),
            Err(Trouble::Gone) => true,
            // That says nothing about the sign-in...
            Err(_) => false,
        },
    )
}

/// Use a new sign-in for a connection, and end the one it had.
pub async fn replace(server: &McpServer, login: &Login, finished: Finished) -> laravel::Result<()> {
    let secret = write_holder(&finished.holder)?;
    let before = connections::replace_way_in(server, login, Some(&finished.address), &secret).await;

    match before {
        Ok(Some(before)) => end(&before).await,
        // Nothing here remembers the new one, so it shouldn't stay open there...
        unsaved => {
            end_holder(finished.holder).await?;

            unsaved.map(drop)
        }
    }
}

/// Remove a connection, and end its sign-in.
pub async fn remove(server: McpServer) -> laravel::Result<()> {
    let person = Person::from(&server);
    let removed = db::transaction(async |_tx| {
        let Some(server) = McpServer::find(server.id).await? else {
            return Ok(None);
        };
        let holder = read_holder(&server);
        connection_names::retire(&server).await?;
        server.delete().await?;

        Ok(holder)
    })
    .await?;

    if let Some(holder) = removed {
        end_holder(holder).await?;
    }

    connections::tell(person).await
}

async fn end(server: &McpServer) -> laravel::Result<()> {
    match read_holder(server) {
        Some(holder) => end_holder(holder).await,
        None => Ok(()),
    }
}

pub async fn end_holder(holder: Holder) -> laravel::Result<()> {
    // Also for someone who may not use it any more...
    let key = saved()
        .await?
        .and_then(|setting| decrypt_string(&setting.encrypted_key).ok());

    match key {
        Some(key) => end_all(key, vec![holder]).await,
        None => Ok(()),
    }
}

/// Nobody has to wait for that.
async fn end_all(key: String, holders: Vec<Holder>) -> laravel::Result<()> {
    let composio = laravel::resolve::<Composio>().await?;

    task::spawn(async move {
        for holder in holders {
            composio.end(&key, &holder).await;
        }
    });

    Ok(())
}
