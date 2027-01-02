use laravel::prelude::*;
use laravel::session::Session;

use crate::actions::audit::{self, Record};
use crate::actions::devices::Login;
use crate::actions::registered_apps::{self, BadApp, Copied, Whose};
use crate::http::handlers::connection_sign_ins::read_secret;
use crate::http::handlers::connections::refused;
use crate::models::{Did, InstallPolicy, RegisteredApp, RegisteredAppPolicy, User};
use crate::services::registrars::Registrar;

#[laravel::input]
#[validate(authenticated)]
pub struct NewApp {
    /// The ID of the company it's registered with.
    #[validate(required, max_length(100))]
    pub registrar: String,
    #[validate(required, max_length(2000))]
    pub client_id: String,
    #[validate(required, max_length(2000))]
    pub client_secret: String,
    /// Whether everyone on this install signs in with it, rather than only them.
    pub for_everyone: Option<bool>,
}

#[laravel::input]
#[validate(authorize(RegisteredAppPolicy::manage, route))]
pub struct EditApp {
    #[validate(required, max_length(2000))]
    pub client_id: String,
    #[validate(required, max_length(2000))]
    pub client_secret: String,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(input): Valid<NewApp>,
) -> laravel::Result<Redirect> {
    let whose = if input.for_everyone.unwrap_or_default() {
        user.authorize(InstallPolicy::manage, ()).await?;

        Whose::Everyones
    } else {
        Whose::Own(user.id)
    };
    let registrar = known(&input.registrar).await?;
    let copied = checked(&user, &registrar, input.client_id, input.client_secret).await?;

    if !registered_apps::keep(&Login::of(&session), &registrar, whose, &copied).await? {
        return Err(refused(
            "client_id",
            format!("There’s an app for {} here already, so just sign in.", registrar.name),
        ));
    }

    did(&user, whose, Did::AppRegistered).save().await?;

    Ok(Redirect::back())
}

/// Enter another secret, or another app. Nobody can read the ones that are saved.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    registered_app: RegisteredApp,
    session: Session,
    Valid(input): Valid<EditApp>,
) -> laravel::Result<Redirect> {
    let registrar = known(&registered_app.registrar).await?;
    let copied = checked(&user, &registrar, input.client_id, input.client_secret).await?;
    registered_apps::change(&Login::of(&session), &registered_app, &copied).await?;

    did(&user, whose(&registered_app), Did::AppRegistered).save().await?;

    Ok(Redirect::back())
}

/// Let everyone on the install sign in with an app that's someone's own so far.
pub async fn share(
    Authenticated(user): Authenticated<User>,
    registered_app: RegisteredApp,
    session: Session,
) -> laravel::Result<Redirect> {
    user.authorize(RegisteredAppPolicy::manage, &registered_app).await?;
    user.authorize(InstallPolicy::manage, ()).await?;

    if !registered_apps::share(&Login::of(&session), &registered_app).await? {
        return Err(refused("share", "Everyone here has an app for that already."));
    }

    did(&user, Whose::Everyones, Did::AppRegistered).save().await?;

    Ok(Redirect::back())
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    registered_app: RegisteredApp,
) -> laravel::Result<Redirect> {
    user.authorize(RegisteredAppPolicy::manage, &registered_app).await?;
    let whose = whose(&registered_app);
    registered_apps::remove(registered_app).await?;

    did(&user, whose, Did::AppRegistrationRemoved).save().await?;

    Ok(Redirect::back())
}

fn whose(app: &RegisteredApp) -> Whose {
    app.user_id.map_or(Whose::Everyones, Whose::Own)
}

/// What was done with an app. One that's for everyone is a matter of the install.
fn did(user: &User, whose: Whose, with_their_own: Did) -> Record {
    match whose {
        Whose::Everyones => audit::by(user, Did::InstallChanged).detail("an app that everyone signs in with"),
        Whose::Own(_) => audit::by(user, with_their_own),
    }
}

async fn known(registrar: &str) -> laravel::Result<Registrar> {
    registered_apps::registrar(registrar)
        .await?
        .ok_or_else(|| laravel::abort(404))
}

async fn checked(user: &User, registrar: &Registrar, id: String, secret: String) -> laravel::Result<Copied> {
    let copied = Copied {
        id: read_secret("client_id", Some(id))?.unwrap_or_default(),
        secret: read_secret("client_secret", Some(secret))?.unwrap_or_default(),
    };

    registered_apps::check(user, registrar, &copied)
        .await?
        .map_err(|bad| match bad {
            BadApp::Id(reason) => refused("client_id", reason),
            BadApp::Secret(reason) => refused("client_secret", reason),
        })?;

    Ok(copied)
}
