//! Logging in with the provider that whoever runs the install connected.

use laravel::cache;
use laravel::crypt::{decrypt_string, encrypt_string};
use laravel::db::{self, Json};
use laravel::hash::Password;
use laravel::model::{create, update};
use laravel::session::Session;
use laravel::time::ToSpan;
use serde::{Deserialize, Serialize};
use url::Host;

use crate::actions::confirmations::Confirmation;
use crate::actions::devices::Login;
use crate::actions::invites::hash;
use crate::actions::spaces::{self, NewAccount};
use crate::actions::{devices, invites, members};
use crate::models::{SsoAccount, SsoSetting, User};
use crate::services::feed::Feed;
use crate::services::oidc::{Callback, Client, Identity, Problem, Provider, Secrets};

/// Where the provider sends people back to.
pub const CALLBACK_PATH: &str = "/login/sso/callback";

pub const MAX_DOMAINS: usize = 20;

/// How long someone has at the provider.
const MINUTES: i64 = 10;

pub async fn current() -> laravel::Result<Option<SsoSetting>> {
    SsoSetting::query().order_by(SsoSetting::id.asc()).first().await
}

/// The setting as it is now, if it's still the same provider. Someone was there with an earlier copy of
/// it, and whoever runs the old one could hold back its answer until it's another. So ask in the
/// transaction that saves something.
pub async fn still(setting: &SsoSetting) -> laravel::Result<Option<SsoSetting>> {
    Ok(current().await?.filter(|now| now.mark() == setting.mark()))
}

/// The setting, if there's no other way to log in.
pub async fn required() -> laravel::Result<Option<SsoSetting>> {
    Ok(current().await?.filter(|setting| setting.required))
}

/// The exact address to enter at the provider. It never comes from a request.
pub fn callback_address() -> String {
    format!(
        "{}{CALLBACK_PATH}",
        laravel::config().app.url.trim().trim_end_matches('/')
    )
}

impl SsoSetting {
    fn client(&self) -> laravel::Result<Client> {
        Ok(Client {
            id: self.client_id.clone(),
            secret: self.encrypted_secret.as_deref().map(decrypt_string).transpose()?,
        })
    }

    /// The same for as long as nobody enters another provider, client or secret.
    pub fn mark(&self) -> String {
        hash(&format!(
            "{:?}",
            (&self.issuer, &self.client_id, &self.encrypted_secret)
        ))
    }
}

/// What someone goes to the provider for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Purpose {
    LogIn,
    /// They're logged in, and showed that it's them.
    Connect(u64),
    /// They showed whose account it is with their password, which isn't enough by itself. This
    /// is the hash of what's saved of that, because it has to be the same still when they come back.
    ConnectAndLogIn(u64, String),
    /// They show that it's still them.
    Confirm(u64),
    /// The same, for the first payment at a site.
    ConfirmPayment(u64),
}

#[derive(Serialize, Deserialize)]
struct Attempt {
    secrets: Secrets,
    purpose: Purpose,
    issuer: String,
    client_id: String,
    /// Of the browser that began it, so nobody can hand someone the end of their own. Logging out
    /// everywhere else gives it a new one.
    session: String,
    until: i64,
}

/// Begin a sign-in. Returns the provider's address to send the browser to.
pub async fn begin(
    setting: &SsoSetting,
    purpose: Purpose,
    session: &Session,
) -> laravel::Result<Result<String, Problem>> {
    let provider = match Provider::find(&setting.issuer, false).await {
        Ok(provider) => provider,
        Err(problem) => return Ok(Err(problem)),
    };
    let secrets = Secrets::new();
    let again = matches!(purpose, Purpose::Confirm(_) | Purpose::ConfirmPayment(_));
    let page = provider.sign_in_address(&setting.client()?, &callback_address(), &secrets, again);
    let key = key(&secrets.state);
    let attempt = Attempt {
        secrets,
        purpose,
        issuer: setting.issuer.clone(),
        client_id: setting.client_id.clone(),
        session: hash(&session.id()),
        until: (laravel::now().timestamp() + MINUTES.minutes()).as_second(),
    };
    // Not in the session, because another request at the same time would overwrite it there...
    cache::put(
        &key,
        encrypt_string(&serde_json::to_string(&attempt)?)?,
        MINUTES.minutes(),
    )
    .await?;

    Ok(page)
}

/// Why a sign-in led nowhere.
#[derive(Debug, thiserror::Error)]
pub enum Failed {
    #[error("That took too long, or it was begun somewhere else. Try again.")]
    Unknown,
    #[error("{0}")]
    Provider(#[from] Problem),
}

/// Finish the sign-in this browser began. Each counts once.
pub async fn finish(
    state: &str,
    callback: Callback,
    session: &Session,
) -> laravel::Result<Result<(Purpose, SsoSetting, Identity), Failed>> {
    let Some(attempt) = take(state, session).await? else {
        return Ok(Err(Failed::Unknown));
    };
    // It may be another provider by now...
    let setting = current()
        .await?
        .filter(|setting| setting.issuer == attempt.issuer && setting.client_id == attempt.client_id);
    let Some(setting) = setting else {
        return Ok(Err(Failed::Unknown));
    };
    let again = matches!(attempt.purpose, Purpose::Confirm(_) | Purpose::ConfirmPayment(_));
    let client = setting.client()?;
    let identity = async {
        Provider::find(&setting.issuer, false)
            .await?
            .finish(&client, callback, &callback_address(), &attempt.secrets, again)
            .await
    };

    Ok(match identity.await {
        Ok(identity) => Ok((attempt.purpose, setting, identity)),
        Err(problem) => {
            tracing::warn!(%problem, "someone couldn't log in with the provider");
            Err(problem.into())
        }
    })
}

async fn take(state: &str, session: &Session) -> laravel::Result<Option<Attempt>> {
    let key = key(state);
    let Some(saved) = cache::get::<String>(&key).await? else {
        return Ok(None);
    };
    let attempt: Attempt = serde_json::from_str(&decrypt_string(&saved)?)?;
    let is_theirs = attempt.session == hash(&session.id()) && attempt.secrets.state == state;

    // Someone else who has the address can't use it up...
    if !is_theirs || attempt.until <= laravel::now().timestamp().as_second() {
        return Ok(None);
    }

    // Two requests at once would both have found it...
    let is_first = cache::add(&format!("used-{key}"), true, MINUTES.minutes()).await?;
    cache::forget(&key).await?;

    Ok(is_first.then_some(attempt))
}

fn key(state: &str) -> String {
    format!("sso-attempt:{}", hash(state))
}

/// Whose login this is, if they connected it. It's written down as used.
pub async fn owner(setting: &SsoSetting, identity: &Identity) -> laravel::Result<Result<Option<User>, Failed>> {
    db::transaction(async |_tx| {
        if still(setting).await?.is_none() {
            return Ok(Err(Failed::Unknown));
        }

        let account = SsoAccount::query()
            .filter(SsoAccount::issuer.eq(&setting.issuer))
            .filter(SsoAccount::subject.eq(&identity.subject))
            .first()
            .await?;
        let Some(mut account) = account else {
            return Ok(Ok(None));
        };
        let user = User::find(account.user_id).await?;

        update!(account {
            email: identity.email.clone(),
            last_used_at: laravel::now(),
        })
        .await?;

        Ok(Ok(user))
    })
    .await
}

/// How someone showed whose account it is that they connect.
#[derive(Clone, Copy)]
pub enum Shown<'a> {
    /// They're logged in and confirmed it, so this may take the place of what they connected before.
    Login(&'a Login),
    /// They only entered their password, and whoever stole that would shut them out.
    Password(&'a str),
}

/// Let someone log in with who they are at the provider. Returns false if that's someone else's login
/// here, or if theirs is another one already and has to stay.
pub async fn connect(
    user: &User,
    setting: &SsoSetting,
    identity: &Identity,
    shown: Shown<'_>,
) -> laravel::Result<Result<bool, Failed>> {
    let is_theirs = db::transaction(async |_tx| {
        if still(setting).await?.is_none() {
            return Ok(Err(Failed::Unknown));
        }

        let taken = SsoAccount::query()
            .filter(SsoAccount::issuer.eq(&setting.issuer))
            .filter(SsoAccount::subject.eq(&identity.subject))
            .filter(SsoAccount::user_id.ne(user.id))
            .exists()
            .await?;

        let connected = account(user, setting).await?;

        // It took a while at the provider, and they may have been logged out or got a new password...
        let is_allowed = match shown {
            Shown::Login(login) => {
                login.ensure().await?;
                true
            }
            Shown::Password(password) => {
                connected.is_none() && shown_password(&User::find_or_fail(user.id).await?) == password
            }
        };

        if taken || !is_allowed {
            return Ok(Ok(false));
        }
        if connected.is_some_and(|connected| connected.subject == identity.subject) {
            return Ok(Ok(true));
        }

        // This browser comes from there just now, and may ask for more before that's saved...
        let here = match shown {
            Shown::Login(login) => login.device_id(),
            Shown::Password(_) => None,
        };
        disconnect(user, setting, here).await?;
        save(user, setting, identity).await?;

        Ok(Ok(true))
    })
    .await?;

    laravel::resolve::<Feed>().await?.person_changed(user);

    Ok(is_theirs)
}

/// What `Purpose::ConnectAndLogIn` keeps of someone's password.
pub fn shown_password(user: &User) -> String {
    hash(user.password.as_str())
}

/// Whoever came in with it has to log in again where single sign-on is required, except on the `kept` device.
pub async fn disconnect(user: &User, setting: &SsoSetting, kept: Option<u64>) -> laravel::Result<()> {
    SsoAccount::query()
        .filter(SsoAccount::user_id.eq(user.id))
        .filter(SsoAccount::issuer.eq(&setting.issuer))
        .delete()
        .await?;

    devices::forget_sso_of(user, kept).await
}

/// Who someone is at the provider, if they connected it.
pub async fn account(user: &User, setting: &SsoSetting) -> laravel::Result<Option<SsoAccount>> {
    SsoAccount::query()
        .filter(SsoAccount::user_id.eq(user.id))
        .filter(SsoAccount::issuer.eq(&setting.issuer))
        .first()
        .await
}

async fn save(user: &User, setting: &SsoSetting, identity: &Identity) -> laravel::Result<()> {
    create!(SsoAccount {
        user_id: user.id,
        issuer: setting.issuer.clone(),
        subject: identity.subject.clone(),
        email: identity.email.clone(),
        last_used_at: laravel::now(),
    })
    .await?;

    Ok(())
}

/// Why someone nobody here knows gets no account.
#[derive(Debug, PartialEq, Eq)]
pub enum NotJoined {
    NotInvited,
    /// The provider didn't say one that an account can have.
    NoEmail,
    /// It's another provider by now.
    Changed,
}

/// Make an account for someone nobody here knows, if they may have one: with an invite, with an email
/// in a domain that whoever runs the install let in, or because anyone may sign up.
///
/// Never for an email that has an account, and never into that account. Whoever says at a provider that
/// it's theirs may not be who made the account.
pub async fn join(
    setting: &SsoSetting,
    identity: &Identity,
    invite: Option<&str>,
    is_open: bool,
) -> laravel::Result<Result<User, NotJoined>> {
    let Some(email) = &identity.email else {
        return Ok(Err(NotJoined::NoEmail));
    };

    let joined = db::transaction(async |_tx| {
        let Some(setting) = still(setting).await? else {
            return Ok(Err(NotJoined::Changed));
        };
        let is_let_in = identity
            .domain
            .as_ref()
            .is_some_and(|domain| setting.domains.contains(domain));

        if User::query().filter(User::email.eq(email)).exists().await? {
            return Ok(Err(NotJoined::NotInvited));
        }

        let space_id = match invite {
            Some(token_hash) => invites::claim(token_hash).await?,
            None => None,
        };

        if space_id.is_none() && !is_let_in && !is_open {
            return Ok(Err(NotJoined::NotInvited));
        }

        let name = identity.name.as_deref().unwrap_or(email);
        // Nobody knows it, so it logs nobody in until they choose one...
        let password = Password::from(laravel::str::random(64));
        let mut user = spaces::create_account(NewAccount {
            name,
            email,
            password: &password,
        })
        .await?;
        update!(user { has_password: false }).await?;
        save(&user, &setting, identity).await?;

        if let Some(space_id) = space_id {
            members::add(&user, space_id).await?;
        }

        Ok(Ok((user, space_id)))
    })
    .await?;

    let (user, space_id) = match joined {
        Ok(joined) => joined,
        Err(reason) => return Ok(Err(reason)),
    };

    if let Some(space_id) = space_id {
        members::announce(&user, space_id).await?;
    }

    Ok(Ok(user))
}

/// What whoever runs the install enters.
pub struct Choice<'a> {
    pub name: &'a str,
    pub issuer: &'a str,
    pub client_id: &'a str,
    /// Nothing to keep the one it has.
    pub secret: Option<&'a str>,
    pub domains: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum BadChoice {
    /// It would log everyone out for good if it didn't work.
    Required,
    Provider(Problem),
}

/// Save the provider, once it answers.
pub async fn choose(choice: Choice<'_>, confirmation: &Confirmation) -> laravel::Result<Result<(), BadChoice>> {
    let provider = match Provider::find(choice.issuer, true).await {
        Ok(provider) => provider,
        Err(problem) => return Ok(Err(BadChoice::Provider(problem))),
    };
    let encrypted_secret = choice.secret.map(encrypt_string).transpose()?;

    confirmation
        .transaction(async || {
            let Some(mut setting) = current().await? else {
                create!(SsoSetting {
                    name: choice.name,
                    issuer: &provider.issuer,
                    client_id: choice.client_id,
                    encrypted_secret: encrypted_secret,
                    domains: Json(choice.domains),
                })
                .await?;

                return Ok(Ok(()));
            };
            let is_same_provider = setting.issuer == provider.issuer;
            let is_same = is_same_provider && setting.client_id == choice.client_id && encrypted_secret.is_none();

            if !is_same && setting.required {
                return Ok(Err(BadChoice::Required));
            }

            // A secret is only for the provider it was entered for...
            let encrypted_secret =
                encrypted_secret.or_else(|| setting.encrypted_secret.clone().filter(|_| is_same_provider));

            update!(setting {
                name: choice.name,
                issuer: &provider.issuer,
                client_id: choice.client_id,
                encrypted_secret: encrypted_secret,
                domains: Json(choice.domains),
            })
            .await?;

            // Nobody has logged in with it as it is now, so it can't be required yet...
            if !is_same {
                devices::forget_sso().await?;
            }

            Ok(Ok(()))
        })
        .await
}

/// Make it the only way to log in, or not. Then `devices::end_without_sso` logs out who came another way.
pub async fn set_required(mut setting: SsoSetting, required: bool) -> laravel::Result<()> {
    update!(setting { required: required }).await?;

    Ok(())
}

pub async fn turn_off() -> laravel::Result<()> {
    SsoSetting::query().delete().await?;

    devices::forget_sso().await
}

/// Read domains as people write them, or give back the first that isn't one.
pub fn read_domains(text: &str) -> Result<Vec<String>, String> {
    let mut domains = Vec::new();

    for part in text.split([',', ' ', '\n', '\t']).filter(|part| !part.is_empty()) {
        let name = part.strip_prefix('@').unwrap_or(part);
        let Ok(Host::Domain(domain)) = Host::parse(name) else {
            return Err(part.to_owned());
        };

        if !domain.contains('.') || domain.ends_with('.') {
            return Err(part.to_owned());
        }

        if !domains.contains(&domain) {
            domains.push(domain);
        }
    }

    Ok(domains)
}
