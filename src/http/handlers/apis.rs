use laravel::http::Response;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::session::Session;

use crate::actions::apis::{self, Preview, Source};
use crate::actions::connection_names;
use crate::actions::connections::{self, NewServer};
use crate::actions::devices::Login;
use crate::actions::{expiries, spaces};
use crate::http::handlers::connections::{self as pages, NAME_IS_TAKEN, read_way_in, refused};
use crate::http::handlers::model_connections::read_end;
use crate::models::{ServerKind, SignIn, User};
use crate::services::api::Api;
use crate::services::mcp::{self, Credential, Failure};

/// Room for a pasted description, in whatever way it's written down.
pub const MAX_BODY_BYTES: usize = 8 * 1024 * 1024;

/// A description, by its address or as text.
#[laravel::input]
#[validate(authenticated)]
pub struct Described {
    #[validate(max_length(2000))]
    pub place: Option<String>,
    #[validate(max_length(3000000))]
    pub text: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct NewApi {
    #[validate(max_length(2000))]
    pub place: Option<String>,
    #[validate(max_length(3000000))]
    pub text: Option<String>,
    /// The site's own name is used if this is empty.
    #[validate(max_length(60))]
    pub name: Option<String>,
    /// Where the API is, as its owner confirmed it.
    #[validate(required, max_length(2000))]
    pub address: String,
    pub sign_in: SignIn,
    #[validate(max_length(100))]
    pub header_name: Option<String>,
    #[validate(max_length(8000))]
    pub secret: Option<String>,
    /// The day it ends, if they know.
    #[validate(max_length(20))]
    pub expires_on: Option<String>,
    /// The nanos that may use it. Leave out for all of them.
    #[validate(max_items(1000))]
    pub nano_ids: Option<Vec<u64>>,
}

pub async fn create(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    Ok(inertia::render(
        "Settings/NewApi",
        props! { nanos => spaces::choices(&user).await? },
    ))
}

/// Show what an API says about itself. Nothing is saved.
pub async fn preview(
    Authenticated(user): Authenticated<User>,
    Valid(input): Valid<Described>,
) -> laravel::Result<Json<Preview>> {
    let source = read_source(&user, input.place, input.text).await?;
    let description = apis::read(user.id, &source)
        .await?
        .map_err(|failure| unreadable(&source, &failure))?;

    Ok(Json(Preview::of(&description, &source)))
}

/// Connect an API. It's asked nothing yet, because no operation is sure to change nothing.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(input): Valid<NewApi>,
) -> laravel::Result<Response> {
    let address = connections::read_address(user.id, &input.address)
        .await?
        .map_err(|reason| refused("address", reason))?;

    // Nothing connects to it yet, which is when a name on this network would show...
    if let Some(reason) = address.refusal().await {
        return Err(refused("address", reason));
    }

    let name = input.name.unwrap_or_else(|| address.host.clone());

    if connection_names::is_taken((&user).into(), &name, None).await? {
        return Err(refused("name", NAME_IS_TAKEN));
    }

    if input.sign_in == SignIn::Oauth {
        return Err(refused("sign_in", "Nanocrew can't sign in to an API that way yet."));
    }

    let ends = read_end(
        &user,
        input.expires_on.as_deref().filter(|_| input.sign_in != SignIn::None),
    )?;
    let way_in = read_way_in(input.sign_in, input.header_name, input.secret)?;
    let source = read_source(&user, input.place, input.text).await?;
    let description = apis::read(user.id, &source)
        .await?
        .map_err(|failure| unreadable(&source, &failure))?;
    // Its secret only goes along when a nano uses a tool...
    let opened = Api::new(address.clone(), Credential::None)
        .map(|api| mcp::Session::of_api(api, description.tools))
        .map_err(|failure| refused("address", failure.explain_unnamed()))?;
    let new = NewServer {
        name,
        kind: ServerKind::Api,
        address,
        description_address: match source {
            Source::At(place) => Some(place.url),
            Source::Text(_) => None,
        },
        sign_in: input.sign_in,
        header_name: way_in.header_name,
        secret: way_in.secret,
        nano_ids: input.nano_ids,
        on_computers: false,
    };
    let server = connections::add(&user, &Login::of(&session), new, Ok(&opened)).await?;
    Box::pin(expiries::begin(&server, ends)).await?;

    Ok(redirect!(pages::show, &server).into_response())
}

async fn read_source(user: &User, place: Option<String>, text: Option<String>) -> laravel::Result<Source> {
    match (place, text) {
        (Some(place), _) => match apis::read_place(user.id, &place).await? {
            Ok(place) => Ok(Source::At(place)),
            Err(reason) => Err(refused("place", reason)),
        },
        (None, Some(text)) => Ok(Source::Text(text)),
        (None, None) => Err(refused("place", "Enter where the description is.")),
    }
}

fn unreadable(source: &Source, failure: &Failure) -> laravel::Error {
    let field = match source {
        Source::At(_) => "place",
        Source::Text(_) => "text",
    };

    refused(field, failure.explain_unnamed())
}
