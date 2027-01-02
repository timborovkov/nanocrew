use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, Inertia, Page, props};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::session::Session;
use laravel::validation::{ValidRequest, invalid};

use crate::actions::audit;
use crate::actions::devices;
use crate::actions::sso::{self, Purpose};
use crate::http::handlers::{invites, nanos, push_subscriptions, registrations, sso_logins};
use crate::models::{Did, SsoSetting, User};
use crate::services::passkeys::Site;

#[laravel::input]
#[validate(anyone)]
pub struct Login {
    #[transform(lowercase)]
    #[validate(required, email)]
    pub email: String,
    #[validate(required)]
    pub password: Password,
}

#[laravel::auth::page(login)]
pub async fn create() -> laravel::Result<Page> {
    let can_register = registrations::is_open().await?;
    let sso = sso_logins::offer().await?;
    let is_required = sso.as_ref().is_some_and(|sso| sso.required);

    Ok(inertia::render(
        "Auth/Login",
        props! {
            can_register,
            // Where passkeys work, if anywhere. The page offers them only there...
            passkey_origin => Site::here().filter(|_| !is_required).map(|site| site.origin),
            sso,
        },
    ))
}

pub async fn store(auth: Auth<User>, session: Session, form: ValidRequest<Login>) -> laravel::Result<Response> {
    if let Some(setting) = sso::required().await? {
        return connect_first(&auth, &session, &setting, &form).await;
    }

    let attempt = auth
        .attempt(&form.email, &form.password)
        .remember(true)
        .throttle(Limit::per_minute(5))
        .await;

    if let Err(error) = attempt {
        note_failed(&form.email).await?;

        return Err(error);
    }

    Ok(go_on(&session).into_response())
}

/// With only single sign-on, a password still shows whose account it is, so its owner can connect it. It
/// takes both to get in.
async fn connect_first(
    auth: &Auth<User>,
    session: &Session,
    setting: &SsoSetting,
    form: &ValidRequest<Login>,
) -> laravel::Result<Response> {
    // As often as with a login, but it takes no login to count...
    let key = format!("connect-first:{}:{}", form.email, form.request().ip_network());

    if rate_limit::attempt(&key, Limit::per_minute(5)).await?.is_err() {
        invalid!(email => "That was tried too often. Wait a minute.");
    }

    let Some(user) = auth.validate(&form.email, &form.password).await? else {
        note_failed(&form.email).await?;
        invalid!(email => "These credentials do not match our records.");
    };

    if sso::account(&user, setting).await?.is_some() {
        invalid!(email => format!("Your account is connected already. Log in with {}.", setting.name));
    }

    sso_logins::send_away(
        session,
        setting,
        Purpose::ConnectAndLogIn(user.id, sso::shown_password(&user)),
    )
    .await
}

/// Where someone goes who just logged in.
pub fn go_on(session: &Session) -> Redirect {
    // They were about to answer one, so that page comes first...
    if invites::opened(session).is_some() {
        return redirect!(invites::show);
    }

    Redirect::intended(nanos::index, ())
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    auth: Auth<User>,
    session: Session,
    inertia: Inertia,
    request: Request,
) -> laravel::Result<Redirect> {
    push_subscriptions::forget(&user, &request).await?;
    devices::leave(&user, &session).await?;
    audit::by(&user, Did::LoggedOut).save().await?;
    auth.logout().await?;

    inertia.clear_history();

    Ok(redirect!(create))
}

/// Keep in the log that a login of theirs failed, if anyone has this email address.
async fn note_failed(email: &str) -> laravel::Result<()> {
    match User::query().filter(User::email.eq(email)).first().await? {
        Some(user) => audit::login_failed((&user).into()).await,
        None => Ok(()),
    }
}
