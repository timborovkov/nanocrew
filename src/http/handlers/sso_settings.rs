use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::{ValidRequest, invalid};
use serde_json::{Value, json};

use crate::actions::confirmations::{Confirmation, Purpose};
use crate::actions::sso::{self, BadChoice, Choice, MAX_DOMAINS};
use crate::actions::{audit, devices, passkeys};
use crate::http::handlers::connection_sign_ins::read_secret;
use crate::http::handlers::sso_accounts;
use crate::http::handlers::sso_accounts::here;
use crate::models::{About, Did, InstallPolicy, SsoAccount, SsoSetting, User};

/// Where whoever runs the install connects a provider.
pub async fn show(Authenticated(user): Authenticated<User>, session: Session) -> laravel::Result<Page> {
    user.authorize(InstallPolicy::manage, ()).await?;
    let setting = sso::current().await?;
    let connected_here = match &setting {
        Some(setting) => sso::account(&user, setting).await?.is_some(),
        None => false,
    };
    let people = User::query().count().await?;
    let connected = match &setting {
        Some(setting) => {
            SsoAccount::query()
                .filter(SsoAccount::issuer.eq(&setting.issuer))
                .count()
                .await?
        }
        None => 0,
    };

    // Whether this browser came that way, so requiring it doesn't lock them out...
    let (accounts, proved) = match &setting {
        Some(setting) => (
            accounts(&user, setting).await?,
            is_ready(&user, setting, &session).await?,
        ),
        None => (Vec::new(), false),
    };

    Ok(inertia::render(
        "Settings/Sso",
        props! {
            setting => setting.map(|setting| json!({
                "name": setting.name,
                "issuer": setting.issuer,
                "client_id": setting.client_id,
                "has_secret": setting.encrypted_secret.is_some(),
                "domains": setting.domains.join(", "),
                "required": setting.required,
            })),
            callbackAddress => sso::callback_address(),
            proved,
            accounts,
            unconnected => people.saturating_sub(connected),
            withoutPassword => User::query().filter(User::has_password.eq(false)).count().await?,
            hasPassword => user.has_password,
            connected => connected_here,
            passkeyOrigin => passkeys::origin_to_use(&user).await?,
        },
    ))
}

/// Whether they know that it works for them, so requiring it wouldn't lock them out.
async fn is_ready(user: &User, setting: &SsoSetting, session: &Session) -> laravel::Result<bool> {
    Ok(devices::is_proved(session).await? && sso::account(user, setting).await?.is_some())
}

/// Who is connected as whom, because only that decides who gets in.
async fn accounts(viewer: &User, setting: &SsoSetting) -> laravel::Result<Vec<Value>> {
    let mut cards = Vec::new();

    for account in SsoAccount::query()
        .filter(SsoAccount::issuer.eq(&setting.issuer))
        .with(SsoAccount::user)
        .order_by(SsoAccount::id.asc())
        .get()
        .await?
    {
        let user = &account.user;
        cards.push(json!({
            "id": account.id,
            "name": user.name,
            "email": user.email,
            "email_there": account.email,
            "is_you": user.id == viewer.id,
        }));
    }

    Ok(cards)
}

#[laravel::input]
#[validate(authorize(InstallPolicy::manage))]
pub struct SsoSettings {
    #[validate(required, max_length(40))]
    pub name: String,
    #[validate(required, max_length(500))]
    pub issuer: String,
    #[validate(required, max_length(500))]
    pub client_id: String,
    /// Left out to keep the one it has, which nobody can read again.
    #[validate(max_length(2000))]
    pub client_secret: Option<String>,
    #[validate(max_length(2000))]
    pub domains: Option<String>,
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    session: Session,
    input: ValidRequest<SsoSettings>,
) -> laravel::Result<Redirect> {
    let confirmation = Confirmation::of(&user, &session, input.request(), Purpose::Login);
    confirmation.ensure().await?;

    let secret = read_secret("client_secret", input.client_secret.clone())?;
    let domains = match sso::read_domains(input.domains.as_deref().unwrap_or_default()) {
        Ok(domains) if domains.len() > MAX_DOMAINS => {
            invalid!(domains => format!("That’s more than {MAX_DOMAINS}."))
        }
        Ok(domains) => domains,
        Err(text) => invalid!(domains => format!("“{text}” isn’t a domain, like example.com.")),
    };
    let choice = Choice {
        name: input.name.trim(),
        issuer: &input.issuer,
        client_id: input.client_id.trim(),
        secret: secret.as_deref(),
        domains,
    };

    match sso::choose(choice, &confirmation).await? {
        Ok(()) => {
            audit::by(&user, Did::SsoSetUp).save().await?;

            Ok(redirect!(show))
        }
        Err(BadChoice::Provider(problem)) => invalid!(issuer => problem.to_string()),
        Err(BadChoice::Required) => {
            invalid!(issuer => "Stop requiring it first. If the new details were wrong, nobody could log in.")
        }
    }
}

/// Go back to only passwords and passkeys. What people connected is kept, in case it comes back.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    session: Session,
    request: Request,
) -> laravel::Result<Redirect> {
    user.authorize(InstallPolicy::manage, ()).await?;
    Confirmation::of(&user, &session, &request, Purpose::Login)
        .transaction(sso::turn_off)
        .await?;

    audit::by(&user, Did::SsoTurnedOff).save().await?;

    Ok(redirect!(show))
}

/// Make it the only way to log in.
pub async fn require(
    Authenticated(user): Authenticated<User>,
    session: Session,
    request: Request,
) -> laravel::Result<Redirect> {
    user.authorize(InstallPolicy::manage, ()).await?;
    let confirmation = Confirmation::of(&user, &session, &request, Purpose::Login);

    // Or someone could change the provider in between, to one that nobody has tried...
    confirmation
        .transaction(async || {
            let setting = here().await?;

            if !is_ready(&user, &setting, &session).await? {
                invalid!(required => format!("Log in with {} here first, so you know that it works.", setting.name));
            }

            sso::set_required(setting, true).await
        })
        .await?;
    devices::end_without_sso().await?;

    audit::by(&user, Did::SsoRequired).save().await?;

    Ok(redirect!(show))
}

pub async fn stop_requiring(
    Authenticated(user): Authenticated<User>,
    session: Session,
    request: Request,
) -> laravel::Result<Redirect> {
    user.authorize(InstallPolicy::manage, ()).await?;
    Confirmation::of(&user, &session, &request, Purpose::Login)
        .transaction(async || sso::set_required(here().await?, false).await)
        .await?;

    audit::by(&user, Did::SsoNotRequired).save().await?;

    Ok(redirect!(show))
}

/// Disconnect someone, for when the provider calls them something else now, or it was the wrong account.
/// Whoever came in with it is out. With their password, they can connect again.
pub async fn disconnect(
    Authenticated(user): Authenticated<User>,
    session: Session,
    account: SsoAccount,
    request: Request,
) -> laravel::Result<Redirect> {
    user.authorize(InstallPolicy::manage, ()).await?;
    let confirmation = Confirmation::of(&user, &session, &request, Purpose::Login);
    confirmation.ensure().await?;
    let owner = User::find_or_fail(account.user_id).await?;

    if !owner.has_password {
        invalid!(account => format!(
            "{} has no password, and couldn’t log in any more. Run nanocrew reset-password on the server first.",
            owner.name
        ));
    }

    if owner.id == user.id {
        return sso_accounts::destroy(Authenticated(user), session, request).await;
    }

    let owner = confirmation
        .transaction(async || {
            account.delete().await?;
            devices::end_logins(owner.id, "", None, None).await
        })
        .await?;
    devices::tell(&owner).await?;

    audit::by(&user, Did::SsoEnded)
        .about(About::User, owner.id)
        .save()
        .await?;

    Ok(Redirect::back())
}
