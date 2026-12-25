use laravel::http::client::reqwest::Url;
use laravel::prelude::*;
use laravel::session::Session;

use crate::actions::chatgpt;
use crate::actions::devices::Login;
use crate::actions::welcome::Step;
use crate::app::host_of;
use crate::http::handlers::{model_connections, welcome};
use crate::models::{ModelConnection, ModelConnectionPolicy, Provider, User};
use crate::services::chatgpt::{self as openai, Attempt, Callback};
use crate::services::providers::Refusal;

/// Why the last sign-in didn't work, for the page people land on.
pub const REFUSAL: &str = "chatgpt_refusal";

#[laravel::query]
pub struct SignIn {
    /// The connection to sign in to again.
    pub connection: Option<u64>,
    /// Whether the link is on the welcome. One that opens a new tab doesn't say where it was.
    #[default]
    pub welcome: bool,
}

#[laravel::input]
#[validate(authenticated)]
pub struct PastedAddress {
    #[validate(max_length(4000))]
    pub address: String,
}

/// Send someone to ChatGPT to sign in.
pub async fn create(
    Authenticated(user): Authenticated<User>,
    Query(input): Query<SignIn>,
    session: Session,
    request: Request,
) -> laravel::Result<Redirect> {
    let connection = match input.connection {
        Some(id) => {
            let connection = ModelConnection::find_or_fail(id).await?;
            user.authorize(ModelConnectionPolicy::manage, &connection).await?;

            if connection.provider != Provider::ChatGpt {
                laravel::abort!(404);
            }

            Some(connection)
        }
        None => None,
    };

    // An account that can't be read any more is added to its connection like a new one...
    let account = connection.as_ref().and_then(chatgpt::open);
    let again = connection.as_ref().map(|connection| connection.id);
    let mut attempt = Attempt::new(local_port(&request), again, account.as_ref());
    attempt.from_welcome = input.welcome || welcome::is_from(request.headers());
    let url = attempt.url(&openai::host_id(), account.as_ref())?;

    chatgpt::begin(&user, &Login::of(&session), &attempt).await?;

    Ok(Redirect::to(url))
}

/// Where ChatGPT sends people back to, when Nanocrew runs on their own machine.
pub async fn show(user: Option<Authenticated<User>>, session: Session, request: Request) -> laravel::Result<Redirect> {
    let address = request.full_url();
    let callback = Callback::read(&address);

    let waiting = match user {
        Some(Authenticated(user)) => chatgpt::waiting(&user, &Login::of(&session), &callback)
            .await?
            .map(|attempt| (user, attempt)),
        None => None,
    };

    let page = back(waiting.as_ref().is_some_and(|(_, attempt)| attempt.from_welcome));
    let result = match waiting {
        Some((user, attempt)) if chatgpt::claim(&user, &Login::of(&session), &attempt).await? => {
            chatgpt::finish(user, Login::of(&session), attempt, callback).await?
        }
        Some(_) => return Ok(page),
        // OpenAI only comes back to 127.0.0.1, and a browser on localhost is logged in there...
        None if request.host() == "127.0.0.1" && host_of(&laravel::config().app.url) != "127.0.0.1" => {
            return Ok(Redirect::to(address.replacen("127.0.0.1", "localhost", 1)));
        }
        None => Err(Refusal::address(openai::START_AGAIN)),
    };

    Ok(match result {
        Ok(_) => page,
        Err(refusal) => page.with(REFUSAL, refusal.message),
    })
}

/// Take the address someone ended up at, when Nanocrew runs somewhere else.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(input): Valid<PastedAddress>,
) -> laravel::Result<Redirect> {
    let callback = Callback::read(&input.address);

    let Some(attempt) = chatgpt::waiting(&user, &Login::of(&session), &callback).await? else {
        return Err(model_connections::refused(Refusal::address(
            "That isn't the address from your last sign-in. Copy all of it, or start again.",
        )));
    };

    // Each sign-in works once, also when OpenAI couldn't be reached...
    if !chatgpt::claim(&user, &Login::of(&session), &attempt).await? {
        return Err(model_connections::refused(Refusal::address(openai::START_AGAIN)));
    }

    let page = back(attempt.from_welcome);
    chatgpt::finish(user, Login::of(&session), attempt, callback)
        .await?
        .map_err(model_connections::refused)?;

    Ok(page)
}

/// Where a sign-in began, and so where it ends.
fn back(from_welcome: bool) -> Redirect {
    welcome::back(from_welcome, Step::Model, redirect!(model_connections::index))
}

/// Whether ChatGPT can send this browser straight back here.
pub fn returns_here(request: &Request) -> bool {
    local_port(request).is_some()
}

/// The port this browser reaches Nanocrew at, if that's on its own machine.
fn local_port(request: &Request) -> Option<u16> {
    let url = Url::parse(&request.origin()).ok()?;

    if url.scheme() != "http" || !matches!(url.host_str(), Some("localhost" | "127.0.0.1")) {
        return None;
    }

    url.port_or_known_default()
}
