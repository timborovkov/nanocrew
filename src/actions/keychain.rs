//! The logins someone keeps here for their nanos. A nano only ever hears which there are. What's secret goes
//! from here to `Sandbox::sign_in`, which types it on the login's own site and nowhere else.

use laravel::crypt::{decrypt_string, encrypt_string};
use laravel::db;
use laravel::http::client::reqwest::Url;
use laravel::model::{create, update};
use serde::Serialize;

use crate::actions::devices::Login;
use crate::actions::spaces;
use crate::models::{Nano, Person, SavedLogin, User};
use crate::services::feed::Feed;
use crate::services::one_time_codes::CodeKey;

const MAX_LOGINS: u64 = 500;

/// A login as its owner sees it. Its password never comes back.
#[derive(Serialize)]
pub struct LoginCard {
    id: u64,
    site: String,
    username: String,
    has_code_key: bool,
    all_nanos: bool,
    nano_ids: Vec<u64>,
    asks: bool,
}

/// What someone typed for a login. Without a password or a key for codes, the saved ones stay.
pub struct Typed<'a> {
    pub site: &'a str,
    pub username: &'a str,
    pub password: Option<&'a str>,
    pub code_key: Option<&'a str>,
    /// Whether to delete the key for codes.
    pub without_codes: bool,
}

/// Who may use it, and whether its owner is asked each time.
pub struct Access<'a> {
    pub all_nanos: bool,
    pub nano_ids: &'a [u64],
    pub asks: bool,
}

/// What's wrong with a login, by the field it's about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadLogin {
    Site,
    CodeKey,
    /// There's none, or the site is another one now.
    Password,
    TooMany,
}

/// What's typed to sign in.
pub struct Secrets {
    pub username: String,
    pub password: String,
    pub code: Option<String>,
}

pub async fn cards(person: impl Into<Person>) -> laravel::Result<Vec<LoginCard>> {
    let logins = of(person.into()).await?;

    Ok(logins
        .into_iter()
        .map(|login| LoginCard {
            id: login.id,
            has_code_key: login.encrypted_code_key.is_some(),
            all_nanos: login.all_nanos,
            nano_ids: login.nanos.iter().map(|nano| nano.id).collect(),
            asks: login.asks,
            site: login.site,
            username: login.username,
        })
        .collect())
}

/// Where a login may be typed: the site itself, without what comes after it. Only plain http if they said so.
pub fn read_site(text: &str) -> Option<String> {
    let text = text.trim();
    let address = if text.contains("://") {
        text.to_owned()
    } else {
        format!("https://{text}")
    };
    let url = Url::parse(&address).ok()?;
    let is_web = ["http", "https"].contains(&url.scheme()) && url.host_str().is_some_and(|host| !host.is_empty());

    (is_web && url.username().is_empty() && url.password().is_none()).then(|| url.origin().ascii_serialization())
}

pub async fn add(
    person: impl Into<Person>,
    session: &Login,
    typed: &Typed<'_>,
    access: &Access<'_>,
) -> laravel::Result<Result<(), BadLogin>> {
    let user_id = person.into().id();
    let Some(site) = read_site(typed.site) else {
        return Ok(Err(BadLogin::Site));
    };
    let Some(password) = typed.password else {
        return Ok(Err(BadLogin::Password));
    };
    let Ok(code_key) = read_code_key(typed)? else {
        return Ok(Err(BadLogin::CodeKey));
    };
    let nano_ids = own_nanos(user_id, access.nano_ids).await?;
    let password = encrypt_string(password)?;

    session
        .transaction(async || {
            if is_full(user_id).await? {
                return Ok(Err(BadLogin::TooMany));
            }

            let login = create!(SavedLogin {
                user_id: user_id,
                site: site.as_str(),
                username: typed.username,
                encrypted_password: password.as_str(),
                encrypted_code_key: code_key.clone(),
                all_nanos: access.all_nanos,
                asks: access.asks,
            })
            .await?;
            login.nanos().sync(&nano_ids).await?;
            tell(user_id).await?;

            Ok(Ok(()))
        })
        .await
}

async fn is_full(user_id: u64) -> laravel::Result<bool> {
    let saved = SavedLogin::query().filter(SavedLogin::user_id.eq(user_id));

    Ok(saved.count().await? >= MAX_LOGINS)
}

/// What someone gives a nano that asked for a login.
pub enum Given<'a> {
    /// One they have already.
    Saved(u64),
    New {
        username: &'a str,
        password: &'a str,
        asks: bool,
    },
}

/// Let one nano use a login for a site, and return which one it is. A new password for a username that's saved
/// already replaces the old one. Do it in the transaction that answers the nano.
pub async fn give(
    nano: &Nano,
    person: Person,
    site: &str,
    given: &Given<'_>,
) -> laravel::Result<Result<u64, BadLogin>> {
    let Some(site) = read_site(site) else {
        return Ok(Err(BadLogin::Site));
    };
    let at_site = SavedLogin::query()
        .filter(SavedLogin::user_id.eq(person.id()))
        .filter(SavedLogin::site.eq(site.as_str()));
    let login = match *given {
        Given::Saved(id) => match at_site.filter(SavedLogin::id.eq(id)).first().await? {
            Some(login) => login,
            None => return Err(laravel::abort_with(409, "That login isn’t there any more.")),
        },
        Given::New {
            username,
            password,
            asks,
        } => {
            let password = encrypt_string(password)?;

            match at_site.filter(SavedLogin::username.eq(username)).first().await? {
                Some(mut login) => {
                    update!(login {
                        encrypted_password: password,
                        asks: asks,
                    })
                    .await?;

                    login
                }
                None if is_full(person.id()).await? => return Ok(Err(BadLogin::TooMany)),
                None => {
                    create!(SavedLogin {
                        user_id: person.id(),
                        site: site.as_str(),
                        username: username,
                        encrypted_password: password,
                        all_nanos: false,
                        asks: asks,
                    })
                    .await?
                }
            }
        }
    };

    if !login.all_nanos {
        login.nanos().attach_missing([nano.id]).await?;
    }

    tell(person.id()).await?;

    Ok(Ok(login.id))
}

/// Change what's in a login. For another site it needs its password again, and the key for codes goes: whoever
/// got into someone's Nanocrew could otherwise have a nano type both on a site of their own.
pub async fn change(
    login: &SavedLogin,
    session: &Login,
    typed: &Typed<'_>,
    access: &Access<'_>,
) -> laravel::Result<Result<(), BadLogin>> {
    let Some(site) = read_site(typed.site) else {
        return Ok(Err(BadLogin::Site));
    };
    let Ok(code_key) = read_code_key(typed)? else {
        return Ok(Err(BadLogin::CodeKey));
    };
    let nano_ids = own_nanos(login.user_id, access.nano_ids).await?;
    let password = typed.password.map(encrypt_string).transpose()?;

    session
        .transaction(async || {
            let saved = SavedLogin::query()
                .filter(SavedLogin::id.eq(login.id))
                .lock_for_update()
                .first_or_fail()
                .await?;
            let moves = saved.site != site;

            if moves && password.is_none() {
                return Ok(Err(BadLogin::Password));
            }

            let code_key = match &code_key {
                Some(key) => Some(key.clone()),
                None if moves || typed.without_codes => None,
                None => saved.encrypted_code_key,
            };

            SavedLogin::query()
                .filter(SavedLogin::id.eq(login.id))
                .update()
                .site(site.as_str())
                .username(typed.username)
                .encrypted_password(password.clone().unwrap_or(saved.encrypted_password))
                .encrypted_code_key(code_key)
                .all_nanos(access.all_nanos)
                .asks(access.asks)
                .await?;
            login.nanos().sync(&nano_ids).await?;
            tell(login.user_id).await?;

            Ok(Ok(()))
        })
        .await
}

pub async fn remove(login: SavedLogin) -> laravel::Result<()> {
    let user_id = login.user_id;
    login.delete().await?;

    tell(user_id).await
}

/// Let the nanos that may use a login do that without asking from now on.
pub async fn always_allow(person: Person, id: u64) -> laravel::Result<()> {
    SavedLogin::query()
        .filter(SavedLogin::id.eq(id))
        .filter(SavedLogin::user_id.eq(person.id()))
        .update()
        .asks(false)
        .await?;

    tell(person.id()).await
}

/// Everything someone keeps here.
pub async fn of(person: Person) -> laravel::Result<Vec<SavedLogin>> {
    SavedLogin::query()
        .with(SavedLogin::nanos)
        .filter(SavedLogin::user_id.eq(person.id()))
        .order_by(SavedLogin::id.asc())
        .get()
        .await
}

/// The logins a nano may use when it works for this person. Nobody's run ever gets someone else's.
pub async fn usable(nano: &Nano, person: Person) -> laravel::Result<Vec<SavedLogin>> {
    let logins = of(person).await?;

    Ok(logins
        .into_iter()
        .filter(|login| login.all_nanos || login.nanos.iter().any(|known| known.id == nano.id))
        .collect())
}

/// Read what's secret, right before it's typed.
pub fn open(login: &SavedLogin) -> laravel::Result<Secrets> {
    let key = login.encrypted_code_key.as_deref().map(decrypt_string).transpose()?;
    let now = u64::try_from(laravel::now().timestamp().as_second())?;

    Ok(Secrets {
        username: login.username.clone(),
        password: decrypt_string(&login.encrypted_password)?,
        code: key.and_then(|key| CodeKey::read(&key)).map(|key| key.at(now)),
    })
}

/// The key for codes as it's saved. Nothing if they left it out.
fn read_code_key(typed: &Typed<'_>) -> laravel::Result<Result<Option<String>, ()>> {
    let Some(key) = typed.code_key else {
        return Ok(Ok(None));
    };

    if CodeKey::read(key).is_none() {
        return Ok(Err(()));
    }

    Ok(Ok(Some(encrypt_string(key)?)))
}

/// Leave out the nanos that aren't theirs, or are gone.
pub async fn own_nanos(user_id: u64, nano_ids: &[u64]) -> laravel::Result<Vec<u64>> {
    let user = User::find_or_fail(user_id).await?;
    let nanos = spaces::nanos_of(&user).await?;

    Ok(nanos
        .into_iter()
        .map(|nano| nano.id)
        .filter(|id| nano_ids.contains(id))
        .collect())
}

/// Have someone's open pages read again what they keep for their nanos. It waits for the transaction it's in.
pub(super) async fn tell(user_id: u64) -> laravel::Result<()> {
    db::after_commit(async move || {
        let user = User::find_or_fail(user_id).await?;
        laravel::resolve::<Feed>().await?.person_changed(&user);

        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_login_is_for_exactly_one_site() {
        for (typed, site) in [
            ("x.com", "https://x.com"),
            (" https://X.com/i/flow/login?a=b ", "https://x.com"),
            ("https://example.com:8443/a", "https://example.com:8443"),
            ("http://nas.local", "http://nas.local"),
        ] {
            assert_eq!(read_site(typed).as_deref(), Some(site), "{typed}");
        }

        for typed in [
            "",
            "https://",
            "file:///etc/passwd",
            "https://me:secret@x.com",
            "two words",
        ] {
            assert_eq!(read_site(typed), None, "{typed}");
        }
    }
}
