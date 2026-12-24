use laravel::auth::Auth;
use laravel::http::Response;
use laravel::inertia;
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;
use serde::Serialize;

use crate::actions::devices::Login;
use crate::actions::sso::{self, NotJoined, Purpose, Shown};
use crate::actions::{confirmations, devices};
use crate::config::services::Registration;
use crate::http::handlers::connection_sign_ins::is_at_home;
use crate::http::handlers::{invites, nanos, passkeys, sessions};
use crate::models::{SsoSetting, User};
use crate::services::oidc::{Callback, Identity};

/// What pages for guests say about it.
#[derive(Serialize)]
pub struct Offer {
    pub name: String,
    pub required: bool,
}

pub async fn offer() -> laravel::Result<Option<Offer>> {
    Ok(sso::current().await?.map(|setting| Offer {
        name: setting.name,
        required: setting.required,
    }))
}

#[laravel::query]
pub struct Returned {
    #[default]
    pub state: String,
    pub code: Option<String>,
    pub iss: Option<String>,
    pub error: Option<String>,
}

pub async fn store(session: Session) -> laravel::Result<Response> {
    let setting = sso::current().await?.ok_or_else(|| laravel::abort(404))?;

    send_away(&session, &setting, Purpose::LogIn).await
}

/// Send the browser to the provider.
pub async fn send_away(session: &Session, setting: &SsoSetting, purpose: Purpose) -> laravel::Result<Response> {
    // They come back to that address, and their session would be somewhere else...
    if !is_at_home() {
        let address = &laravel::config().app.url;

        invalid!(sso => format!("Open Nanocrew at {address} for that, because {} sends you back there.", setting.name));
    }

    match sso::begin(setting, purpose, session).await? {
        Ok(page) => Ok(inertia::location(page)?.into_response()),
        Err(problem) => invalid!(sso => problem.to_string()),
    }
}

/// Where the provider sends the browser back to, whatever it went there for.
pub async fn show(
    user: Option<Authenticated<User>>,
    auth: Auth<User>,
    session: Session,
    Query(returned): Query<Returned>,
) -> laravel::Result<Redirect> {
    let user = user.map(|Authenticated(user)| user);
    let callback = Callback {
        code: returned.code,
        issuer: returned.iss,
        error: returned.error,
    };
    let (purpose, setting, identity) = match sso::finish(&returned.state, callback, &session).await? {
        Ok(finished) => finished,
        Err(failed) => return back_with(user.as_ref(), failed.to_string()),
    };

    match (purpose, user) {
        (Purpose::LogIn, None) => log_in(&auth, &session, &setting, &identity).await,
        (Purpose::ConnectAndLogIn(id, password), None) => {
            let owner = User::find_or_fail(id).await?;

            if !sso::connect(&owner, &setting, &identity, Shown::Password(&password)).await? {
                return back_with(
                    None,
                    format!(
                        "Your account or that {} account is connected already, or your password changed.",
                        setting.name
                    ),
                );
            }

            enter(&auth, &session, &owner).await
        }
        (Purpose::Connect(id), Some(user)) if user.id == id => {
            if !sso::connect(&user, &setting, &identity, Shown::Login(&Login::of(&session))).await? {
                return back_with(Some(&user), taken(&setting));
            }

            devices::prove(&session);

            Ok(redirect!(passkeys::index))
        }
        (Purpose::Confirm(id), Some(user)) if user.id == id => {
            let owner = sso::owner(&setting, &identity).await?;

            if owner.is_none_or(|owner| owner.id != id) {
                return back_with(Some(&user), format!("That’s a different {} account.", setting.name));
            }

            devices::prove(&session);

            Ok(redirect!(passkeys::index)
                .with_cookie(confirmations::give(&user, &session, confirmations::Purpose::Login).await?))
        }
        // Someone logged in or out meanwhile...
        (_, Some(_)) => Ok(redirect!(nanos::index)),
        (_, None) => Ok(redirect!(sessions::create)),
    }
}

async fn log_in(
    auth: &Auth<User>,
    session: &Session,
    setting: &SsoSetting,
    identity: &Identity,
) -> laravel::Result<Redirect> {
    if let Some(user) = sso::owner(setting, identity).await? {
        return enter(auth, session, &user).await;
    }

    let invite = invites::opened(session);
    let is_open = laravel::config().section::<Registration>().open;

    match sso::join(setting, identity, invite.as_deref(), is_open).await? {
        Ok(user) => return enter(auth, session, &user).await,
        Err(NotJoined::NoEmail) => {
            return back_with(
                None,
                format!(
                    "Nobody here uses this {0} account yet, and {0} didn’t share an email address that a new account could have.",
                    setting.name
                ),
            );
        }
        Err(NotJoined::NotInvited) => {}
    }

    // The same whether there's an account with their email or not...
    let connect = if setting.required {
        "connect it below with your password"
    } else {
        "log in to that first and connect it in Settings, under Login"
    };

    back_with(
        None,
        format!(
            "Nobody here uses this {} account yet. If you have an account here, {connect}. If not, ask for an invite.",
            setting.name
        ),
    )
}

async fn enter(auth: &Auth<User>, session: &Session, user: &User) -> laravel::Result<Redirect> {
    auth.login(user).remember(true).await?;
    devices::prove(session);

    Ok(sessions::go_on(session))
}

fn taken(setting: &SsoSetting) -> String {
    format!("Someone else here uses that {} account already.", setting.name)
}

fn back_with(user: Option<&User>, problem: String) -> laravel::Result<Redirect> {
    inertia::flash("problem", problem)?;

    Ok(match user {
        Some(_) => redirect!(passkeys::index),
        None => redirect!(sessions::create),
    })
}
