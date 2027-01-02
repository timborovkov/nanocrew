use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::{ValidRequest, invalid};
use serde_json::Value;

use crate::actions::audit;
use crate::actions::confirmations::{Confirmation, Purpose};
use crate::actions::devices;
use crate::actions::passkeys::{self, MAX, New, NotAdded};
use crate::http::handlers::passkey_logins::here;
use crate::http::handlers::sso_accounts;
use crate::models::{Did, Passkey, PasskeyPolicy, User};
use crate::services::feed::Feed;
use crate::services::passkeys::Site;

/// How someone logs in, and where they are.
pub async fn index(Authenticated(user): Authenticated<User>, session: Session) -> laravel::Result<Page> {
    Ok(inertia::render(
        "Settings/Login",
        props! {
            passkeyOrigin => Site::here().map(|site| site.origin),
            passkeys => passkeys::cards(&user).await?,
            devices => devices::cards(&user).await?,
            currentDevice => devices::current(&session),
            hasPassword => user.has_password,
            sso => sso_accounts::card(&user).await?,
        },
    ))
}

pub async fn create(
    Authenticated(user): Authenticated<User>,
    session: Session,
    request: Request,
) -> laravel::Result<Json<Value>> {
    let site = here()?;
    Confirmation::of(&user, &session, &request, Purpose::Login)
        .ensure()
        .await?;

    Ok(Json(passkeys::to_make(&user, &site, &session).await?))
}

/// What a browser sends once a device made a passkey.
#[laravel::input]
#[validate(authenticated)]
pub struct NewPasskey {
    #[validate(required, max_length(60))]
    pub name: String,
    #[validate(required, max_length(8192))]
    pub client_data: String,
    #[validate(required, max_length(32768))]
    pub attestation: String,
    #[validate(max_items(20), each(max_length(40)))]
    pub transports: Vec<String>,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    session: Session,
    feed: Inject<Feed>,
    input: ValidRequest<NewPasskey>,
) -> laravel::Result<Redirect> {
    let site = here()?;
    let confirmation = Confirmation::of(&user, &session, input.request(), Purpose::Login);
    confirmation.ensure().await?;

    let new = New {
        name: &input.name,
        client_data: &input.client_data,
        attestation: &input.attestation,
        transports: &input.transports,
    };

    match passkeys::add(&user, &new, &site, &session, &confirmation).await? {
        Ok(_) => feed.person_changed(&user),
        Err(NotAdded::Refused) => invalid!(passkey => "That didn’t work. Try again."),
        Err(NotAdded::Known) => invalid!(passkey => "That passkey is in use already."),
        Err(NotAdded::TooMany) => {
            invalid!(passkey => format!("You have {MAX} passkeys, which is the most. Remove one first."));
        }
    }

    audit::by(&user, Did::PasskeyAdded).save().await?;

    Ok(Redirect::back())
}

#[laravel::input]
#[validate(authorize(PasskeyPolicy::manage, route))]
pub struct PasskeyName {
    #[validate(required, max_length(60))]
    pub name: String,
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    mut passkey: Passkey,
    feed: Inject<Feed>,
    Valid(input): Valid<PasskeyName>,
) -> laravel::Result<Redirect> {
    update!(passkey { name: input.name }).await?;
    feed.person_changed(&user);

    Ok(Redirect::back())
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    passkey: Passkey,
    session: Session,
    feed: Inject<Feed>,
    request: Request,
) -> laravel::Result<Redirect> {
    user.authorize(PasskeyPolicy::manage, &passkey).await?;
    passkeys::remove(passkey, &Confirmation::of(&user, &session, &request, Purpose::Login)).await?;
    feed.person_changed(&user);

    audit::by(&user, Did::PasskeyRemoved).save().await?;

    Ok(Redirect::back())
}
