use laravel::http::client::reqwest::Url;
use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::actions::chatgpt;
use crate::http::handlers::model_connections;
use crate::models::{ModelConnection, ModelConnectionPolicy, Provider, User};
use crate::services::chatgpt::{self as openai, Attempt, Callback};
use crate::services::providers::Refusal;

const ATTEMPT: &str = "chatgpt_attempt";
/// Why the last sign-in didn't work, for the page people land on.
pub const REFUSAL: &str = "chatgpt_refusal";

#[laravel::query]
pub struct SignIn {
    /// The connection to sign in to again.
    pub connection: Option<u64>,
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
    let attempt = Attempt::new(local_port(&request), again, account.as_ref());
    let url = attempt.url(&openai::host_id(), account.as_ref())?;

    session.put(ATTEMPT, attempt);

    Ok(Redirect::to(url))
}

/// Where ChatGPT sends people back to, when Nanocrew runs on their own machine.
pub async fn show(user: Option<Authenticated<User>>, session: Session, request: Request) -> laravel::Result<Redirect> {
    let address = request.full_url();
    let callback = Callback::read(&address);

    let result = match (user, waiting(&session, &callback)) {
        (Some(Authenticated(user)), Some(attempt)) => {
            session.forget(ATTEMPT);
            chatgpt::finish(user, attempt, callback).await?
        }
        // OpenAI only comes back to 127.0.0.1, and a browser on localhost is logged in there...
        _ if request.host() == "127.0.0.1" => {
            return Ok(Redirect::to(address.replacen("127.0.0.1", "localhost", 1)));
        }
        _ => Err(Refusal::address(openai::START_AGAIN)),
    };
    let page = redirect!(model_connections::index);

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

    let Some(attempt) = waiting(&session, &callback) else {
        return Err(refused(Refusal::address(
            "That isn't the address from your last sign-in. Copy all of it, or start again.",
        )));
    };

    session.forget(ATTEMPT);
    chatgpt::finish(user, attempt, callback).await?.map_err(refused)?;

    Ok(redirect!(model_connections::index))
}

/// Whether ChatGPT can send this browser straight back here.
pub fn returns_here(request: &Request) -> bool {
    local_port(request).is_some()
}

fn waiting(session: &Session, callback: &Callback) -> Option<Attempt> {
    session
        .get::<Attempt>(ATTEMPT)
        .filter(|attempt| attempt.matches(callback))
}

/// The port this browser reaches Nanocrew at, if that's on its own machine.
fn local_port(request: &Request) -> Option<u16> {
    let url = Url::parse(&request.origin()).ok()?;

    if url.scheme() != "http" || !matches!(url.host_str(), Some("localhost" | "127.0.0.1")) {
        return None;
    }

    url.port_or_known_default()
}

fn refused(Refusal { field, message }: Refusal) -> laravel::Error {
    InvalidInput::new().with(field, message).into()
}
