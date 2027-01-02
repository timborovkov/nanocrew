use laravel::db;
use laravel::model::{create, update};
use serde::Serialize;
use uuid::Uuid;

use crate::actions::devices::Login;
use crate::actions::{connections, sign_ins};
use crate::models::{McpServer, Person, RegisteredApp, SignIn, User};
use crate::services::addresses::Address;
use crate::services::mcp::oauth::{self, Client, Found, Grant, Problem};
use crate::services::registrars::{Registrar, Registrars};

/// A company that wants an app registered with it, as someone sees it.
#[derive(Serialize)]
pub struct RegistrarCard {
    #[serde(flatten)]
    registrar: Registrar,
    /// Whether there's an app this person can sign in with, so nobody has to register one.
    ready: bool,
}

/// An app someone registered, for whoever may change it.
#[derive(Serialize)]
pub struct AppCard {
    id: u64,
    /// The company it's registered with.
    registrar: Option<String>,
    name: String,
    /// Not a secret: it's in the address of each sign-in.
    client_id: String,
    /// Whether everyone on this install signs in with it.
    shared: bool,
    /// How many connections would stop working without it, and how many people have them.
    connections: usize,
    people: usize,
}

/// What someone copied from the company's page.
pub struct Copied {
    pub id: String,
    pub secret: String,
}

/// What's wrong with it, by the field it's about.
pub enum BadApp {
    Id(String),
    Secret(String),
}

/// Whose the app is.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Whose {
    Everyones,
    Own(u64),
}

impl Whose {
    fn user_id(self) -> Option<u64> {
        match self {
            Self::Everyones => None,
            Self::Own(user_id) => Some(user_id),
        }
    }
}

/// The company behind a service, if it's one of ours.
pub async fn registrar_at(address: &str) -> laravel::Result<Option<Registrar>> {
    Ok(laravel::resolve::<Registrars>().await?.at(address).cloned())
}

pub async fn registrar(id: &str) -> laravel::Result<Option<Registrar>> {
    Ok(laravel::resolve::<Registrars>().await?.named(id).cloned())
}

pub async fn registrar_cards(user: &User) -> laravel::Result<Vec<RegistrarCard>> {
    let mut cards = Vec::new();

    for registrar in &laravel::resolve::<Registrars>().await?.0 {
        cards.push(registrar_card(user, registrar.clone()).await?);
    }

    Ok(cards)
}

pub async fn registrar_card(user: &User, registrar: Registrar) -> laravel::Result<RegistrarCard> {
    Ok(RegistrarCard {
        ready: usable(user.id, &registrar).await?.is_some() || earlier(user.id, &registrar).await?.is_some(),
        registrar,
    })
}

/// The apps this person may change: their own, and everyone's if they run the install.
pub async fn cards(user: &User) -> laravel::Result<Vec<AppCard>> {
    let registrars = laravel::resolve::<Registrars>().await?;
    let runs_install = User::runs_install(user.id).await?;
    let mut cards = Vec::new();

    for app in RegisteredApp::query()
        .order_by(RegisteredApp::registrar.asc())
        .order_by(RegisteredApp::id.asc())
        .get()
        .await?
    {
        if app.user_id != Some(user.id) && !(runs_install && app.user_id.is_none()) {
            continue;
        }

        let used = used_by(app.id).await?;
        let mut people: Vec<u64> = used.iter().map(|(server, _)| server.user_id).collect();
        people.sort_unstable();
        people.dedup();
        let known = registrars.named(&app.registrar);

        cards.push(AppCard {
            id: app.id,
            registrar: known.map(|registrar| registrar.id.clone()),
            name: known.map_or_else(|| app.registrar.clone(), |registrar| registrar.name.clone()),
            client_id: app.client_id,
            shared: app.user_id.is_none(),
            connections: used.len(),
            people: people.len(),
        });
    }

    Ok(cards)
}

/// Where to sign in to a service: where its company says, if we know, or else where it says itself.
pub async fn find_sign_in(address: &Address) -> laravel::Result<Result<Found, Problem>> {
    Ok(
        match registrar_at(&address.url)
            .await?
            .and_then(|registrar| registrar.sign_in)
        {
            Some(found) => Ok(found),
            None => oauth::discover(address).await,
        },
    )
}

/// The app this person signs in with at a service, if there's one. It's only for the company it's
/// registered with, wherever a server sends people.
pub async fn client_for(
    user_id: u64,
    address: &Address,
    found: &Found,
    redirect: &str,
) -> laravel::Result<Option<Client>> {
    let Some(registrar) = registrar_at(&address.url).await? else {
        return Ok(None);
    };

    if registrar.issuer != found.issuer {
        return Ok(None);
    }

    if let Some((app, secret)) = usable(user_id, &registrar).await? {
        let mut client = found.typed_client(app.client_id, Some(secret), redirect);
        client.registered = Some(app.id);

        return Ok(Some(client));
    }

    earlier(user_id, &registrar).await
}

/// Their own app or else everyone's, with its secret. One that can't be read any more, because
/// `APP_KEY` changed, is as good as none.
async fn usable(user_id: u64, registrar: &Registrar) -> laravel::Result<Option<(RegisteredApp, String)>> {
    for whose in [Whose::Own(user_id), Whose::Everyones] {
        if let Some(app) = saved(&registrar.id, whose).await?
            && let Ok(secret) = laravel::crypt::decrypt_string(&app.encrypted_secret)
        {
            return Ok(Some((app, secret)));
        }
    }

    Ok(None)
}

async fn saved(registrar: &str, whose: Whose) -> laravel::Result<Option<RegisteredApp>> {
    let apps = RegisteredApp::query().filter(RegisteredApp::registrar.eq(registrar));

    match whose.user_id() {
        Some(user_id) => apps.filter(RegisteredApp::user_id.eq(user_id)),
        None => apps.filter(RegisteredApp::user_id.is_null()),
    }
    .first()
    .await
}

/// An app they typed in for one connection, from before those were kept for the others.
async fn earlier(user_id: u64, registrar: &Registrar) -> laravel::Result<Option<Client>> {
    let servers = McpServer::query()
        .filter(McpServer::user_id.eq(user_id))
        .filter(McpServer::sign_in.eq(SignIn::Oauth))
        .order_by(McpServer::id.asc())
        .get()
        .await?;
    let redirect = sign_ins::redirect_address();

    Ok(servers
        .iter()
        .filter(|server| registrar.addresses.contains(&server.address))
        .filter_map(sign_ins::read_grant)
        .filter(|grant| grant.found.issuer == registrar.issuer)
        .map(|grant| grant.client)
        .find(|client| client.typed && client.registered.is_none() && client.works_for(&redirect)))
}

/// A client with its secret. `None` if the app it is was removed or replaced since.
pub async fn with_secret(mut client: Client) -> laravel::Result<Option<Client>> {
    let Some(id) = client.registered else {
        return Ok(Some(client));
    };
    let app = RegisteredApp::find(id).await?.filter(|app| app.client_id == client.id);
    client.secret = app.and_then(|app| laravel::crypt::decrypt_string(&app.encrypted_secret).ok());

    Ok(client.secret.is_some().then_some(client))
}

/// Say what's wrong with what someone copied, as far as that can be told without signing in.
pub async fn check(user: &User, registrar: &Registrar, copied: &Copied) -> laravel::Result<Result<(), BadApp>> {
    if let Some(end) = registrar.id_ends_with
        && !copied.id.ends_with(end)
    {
        return Ok(Err(BadApp::Id(format!(
            "A client ID from {} ends in {end}. Copy it again.",
            registrar.name
        ))));
    }

    if registrar.has_uuids && Uuid::parse_str(&copied.id).is_err() {
        return Ok(Err(BadApp::Id(format!(
            "A client ID from {} looks like 00000000-0000-0000-0000-000000000000. Copy it again.",
            registrar.name
        ))));
    }

    if registrar.has_uuids && Uuid::parse_str(&copied.secret).is_ok() {
        return Ok(Err(BadApp::Secret(
            "That’s the ID of the secret. Copy what’s under “Value” instead.".to_owned(),
        )));
    }

    let unreachable = |reason: &str| Ok(Err(BadApp::Id(reason.to_owned())));
    let address = match registrar.addresses.first() {
        Some(address) => connections::read_address(user.id, address).await?,
        None => return Ok(Ok(())),
    };
    let address = match address {
        Ok(address) => address,
        Err(reason) => return unreachable(reason),
    };
    let redirect = sign_ins::redirect_address();
    let found = find_sign_in(&address).await?;
    let refused = async {
        let found = found?;

        if found.issuer != registrar.issuer {
            return Err(Problem::Other(format!(
                "{} signs people in somewhere else now, so this version of Nanocrew can’t use it.",
                registrar.name
            )));
        }

        let client = found.typed_client(copied.id.clone(), Some(copied.secret.clone()), &redirect);

        found.refuses(&address, &client, &redirect).await
    };

    Ok(match refused.await {
        Ok(false) => Ok(()),
        Ok(true) => Err(BadApp::Secret(format!(
            "{} doesn’t accept that client ID with that secret. Copy both again.",
            registrar.name
        ))),
        Err(Problem::Other(reason)) => Err(BadApp::Id(reason)),
        Err(_) => Err(BadApp::Id(format!("{} couldn’t be asked. Try again.", registrar.name))),
    })
}

/// Keep an app that was checked. It takes the place of the one there was. Returns false, and keeps
/// nothing, if it would be someone's own while there's one for everyone.
pub async fn keep(login: &Login, registrar: &Registrar, whose: Whose, copied: &Copied) -> laravel::Result<bool> {
    let encrypted = laravel::crypt::encrypt_string(&copied.secret)?;

    let changed = login
        .transaction(async || {
            if let Some(app) = saved(&registrar.id, whose).await? {
                return Ok(Some(replace(app, copied, encrypted).await?));
            }

            if whose != Whose::Everyones && saved(&registrar.id, Whose::Everyones).await?.is_some() {
                return Ok(None);
            }

            create!(RegisteredApp {
                registrar: registrar.id.clone(),
                user_id: whose.user_id(),
                client_id: copied.id.clone(),
                encrypted_secret: encrypted,
            })
            .await?;

            Ok(Some(Vec::new()))
        })
        .await?;

    match changed {
        Some(changed) => finish(changed).await.map(|()| true),
        None => Ok(false),
    }
}

/// Use another client ID or secret from now on. With the same ID, what's connected goes on.
pub async fn change(login: &Login, app: &RegisteredApp, copied: &Copied) -> laravel::Result<()> {
    let encrypted = laravel::crypt::encrypt_string(&copied.secret)?;
    let changed = login
        .transaction(async || match RegisteredApp::find(app.id).await? {
            Some(app) => replace(app, copied, encrypted).await,
            None => Err(laravel::abort(404)),
        })
        .await?;

    finish(changed).await
}

async fn replace(mut app: RegisteredApp, copied: &Copied, encrypted: String) -> laravel::Result<Vec<Changed>> {
    let changed = if app.client_id == copied.id {
        go_on(&app).await?
    } else {
        stop(&app, "The app it signs in with was replaced. Sign in again.").await?
    };

    update!(app {
        client_id: copied.id.clone(),
        encrypted_secret: encrypted,
    })
    .await?;

    Ok(changed)
}

/// Let everyone on the install sign in with someone's own app. Returns false, and changes nothing, if
/// they have one already.
pub async fn share(login: &Login, app: &RegisteredApp) -> laravel::Result<bool> {
    login
        .transaction(async || {
            if saved(&app.registrar, Whose::Everyones).await?.is_some() {
                return Ok(false);
            }

            let shared = RegisteredApp::query()
                .filter(RegisteredApp::id.eq(app.id))
                .update()
                .user_id(None::<u64>)
                .await?;

            Ok(shared == 1)
        })
        .await
}

/// Forget an app, and end every sign-in that went through it.
pub async fn remove(app: RegisteredApp) -> laravel::Result<()> {
    let stopped = db::transaction(async |_tx| {
        let Some(app) = RegisteredApp::find(app.id).await? else {
            return Ok(Vec::new());
        };
        let stopped = stop(
            &app,
            "The app it signed in with was removed from Nanocrew. Sign in again.",
        )
        .await?;
        app.delete().await?;

        Ok(stopped)
    })
    .await?;

    finish(stopped).await
}

/// A connection that something happened to because of its app.
struct Changed {
    server: McpServer,
    /// The sign-in it lost, which is still open at the company.
    lost: Option<Grant>,
}

/// Every connection that signed in with an app.
async fn used_by(app_id: u64) -> laravel::Result<Vec<(McpServer, Grant)>> {
    let servers = McpServer::query()
        .filter(McpServer::sign_in.eq(SignIn::Oauth))
        .get()
        .await?;

    Ok(servers
        .into_iter()
        .filter_map(|server| {
            let grant = sign_ins::read_grant(&server)?;

            (grant.client.registered == Some(app_id)).then_some((server, grant))
        })
        .collect())
}

/// Take the sign-ins away from all connections of an app. They'd stop within the hour anyway, each at
/// another moment and without a reason.
async fn stop(app: &RegisteredApp, why: &str) -> laravel::Result<Vec<Changed>> {
    let mut stopped = Vec::new();

    for (server, mut grant) in used_by(app.id).await? {
        connections::sign_out(&server, why).await?;

        // Ended after this is saved, when the app's secret is gone from here...
        if let Some(client) = with_secret(grant.client.clone()).await? {
            grant.client = client;
        }

        stopped.push(Changed {
            server,
            lost: Some(grant),
        });
    }

    Ok(stopped)
}

/// Use the connections again that only stopped because the app's last secret wasn't taken any more, such as one that
/// ended. They still have their sign-ins, so nobody has to sign in again.
async fn go_on(app: &RegisteredApp) -> laravel::Result<Vec<Changed>> {
    let mut back = Vec::new();

    for (mut server, mut grant) in used_by(app.id).await? {
        if !grant.client.refused {
            continue;
        }

        grant.client.refused = false;
        let secret = laravel::crypt::encrypt_string(&sign_ins::write_grant(&grant)?)?;
        update!(server {
            encrypted_secret: Some(secret),
            needs_sign_in: false,
            problem: None::<String>,
        })
        .await?;
        back.push(Changed { server, lost: None });
    }

    Ok(back)
}

async fn finish(changed: Vec<Changed>) -> laravel::Result<()> {
    for Changed { server, lost } in changed {
        if let Some(grant) = lost
            && let Ok(address) = connections::read_address(server.user_id, &server.address).await?
        {
            sign_ins::end(grant, address);
        }

        connections::tell(Person::from(&server)).await?;
    }

    Ok(())
}
