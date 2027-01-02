use laravel::http::Response;
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;
use serde::Serialize;

use crate::actions::audit;
use crate::actions::confirmations::{self, Confirmation};
use crate::actions::sso::{self, Purpose};
use crate::http::handlers::sso_logins;
use crate::models::{Did, SsoSetting, User};
use crate::services::feed::Feed;

/// What someone sees of their own single sign-on.
#[derive(Serialize)]
pub struct Card {
    name: String,
    required: bool,
    connected: bool,
    email: Option<String>,
}

pub async fn card(user: &User) -> laravel::Result<Option<Card>> {
    let Some(setting) = sso::current().await? else {
        return Ok(None);
    };
    let account = sso::account(user, &setting).await?;

    Ok(Some(Card {
        name: setting.name,
        required: setting.required,
        connected: account.is_some(),
        email: account.and_then(|account| account.email),
    }))
}

pub async fn here() -> laravel::Result<SsoSetting> {
    sso::current().await?.ok_or_else(|| laravel::abort(404))
}

/// Let someone log in with who they are at the provider.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    session: Session,
    request: Request,
) -> laravel::Result<Response> {
    let setting = here().await?;
    Confirmation::of(&user, &session, &request, confirmations::Purpose::Login)
        .ensure()
        .await?;

    sso_logins::send_away(&session, &setting, Purpose::Connect(user.id)).await
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    session: Session,
    request: Request,
) -> laravel::Result<Redirect> {
    let confirmation = Confirmation::of(&user, &session, &request, confirmations::Purpose::Login);
    confirmation
        .transaction(async || {
            let setting = here().await?;
            let user = User::find_or_fail(user.id).await?;

            // Or they couldn't log in any more...
            if setting.required {
                invalid!(sso => format!("Everyone here has to log in with {}.", setting.name));
            }
            if !user.has_password {
                invalid!(sso => "Set a password first, or you couldn’t log in any more.");
            }

            sso::disconnect(&user, &setting, None).await
        })
        .await?;
    laravel::resolve::<Feed>().await?.person_changed(&user);

    audit::by(&user, Did::SsoDisconnected).save().await?;

    Ok(Redirect::back())
}
