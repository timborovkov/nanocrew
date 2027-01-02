use laravel::http::Response;
use laravel::inertia;
use laravel::prelude::*;
use laravel::url;

use crate::actions::apis;
use crate::actions::connections::{self, NewServer};
use crate::actions::devices::Login;
use crate::actions::sign_ins::{self, Failed, Origin, Purpose, TypedClient};
use crate::actions::{expiries, work_history};
use crate::http::handlers::connections::{self as pages, no_way_in, refused};
use crate::http::handlers::model_connections::read_end;
use crate::http::handlers::{managed_apps, work_histories};
use crate::models::{McpServer, McpServerPolicy, ServerKind, SignIn, User};
use crate::services::addresses::Address;
use crate::services::apps::{self, App};
use crate::services::mcp::Credential;
use crate::services::mcp::oauth::{self, Callback, Problem};

#[laravel::input]
#[validate(authorize(McpServerPolicy::manage, route))]
pub struct NewSignIn {
    #[validate(max_length(8000))]
    pub secret: Option<String>,
    /// The day it ends, if they know.
    #[validate(max_length(20))]
    pub expires_on: Option<String>,
    #[validate(max_length(2000))]
    pub client_id: Option<String>,
    #[validate(max_length(2000))]
    pub client_secret: Option<String>,
    /// Whether nanos may ask the agent of a work history, which not everyone in a team can allow.
    pub may_ask: Option<bool>,
}

#[laravel::query]
pub struct Returned {
    #[default]
    pub state: String,
    pub code: Option<String>,
    pub iss: Option<String>,
    pub error: Option<String>,
}

/// Sign in to a saved server again.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    mcp_server: McpServer,
    session: Session,
    Valid(input): Valid<NewSignIn>,
) -> laravel::Result<Response> {
    let address = connections::read_address(user.id, &mcp_server.address)
        .await?
        .map_err(|reason| refused("secret", reason))?;

    if mcp_server.sign_in == SignIn::Managed {
        return managed_apps::sign_in_again(&session, &user, &mcp_server).await;
    }

    if mcp_server.sign_in == SignIn::Oauth {
        let purpose = Purpose::Again {
            server_id: mcp_server.id,
            may_ask: input.may_ask.unwrap_or(false),
        };
        let client = read_client(input.client_id, input.client_secret)?;

        return send_away(&session, user.id, &address, purpose, client, Some(&mcp_server)).await;
    }

    let ends = read_end(&user, input.expires_on.as_deref())?;
    let Some(secret) = read_secret("secret", input.secret)? else {
        // They may only want to say when the one that's saved ends...
        if ends.at.is_none() && !mcp_server.expires_typed {
            return Err(refused("secret", "Enter the new one."));
        }

        Box::pin(expiries::begin(&mcp_server, ends)).await?;

        return Ok(redirect!(pages::show, &mcp_server).into_response());
    };
    let secret = match (&mcp_server.header_name, apps::at(&mcp_server.address)) {
        (Some(name), Some(app)) => match app.header(&secret) {
            Some((own, value)) if own == name => value,
            _ => secret,
        },
        _ => secret,
    };
    let credential = match &mcp_server.header_name {
        Some(name) => Credential::Header(name.clone(), secret.clone()),
        None => Credential::Bearer(secret.clone()),
    };

    let own = mcp_server.description_address.as_deref().and_then(apps::key_api_at);
    let tried = match (mcp_server.kind, own) {
        (ServerKind::Mcp, _) => connections::connect(user.id, &address, &credential).await?.err(),
        (ServerKind::Api, Some(api)) => apis::open_with_key(user.id, api, &secret).await?.err(),
        // It has nothing to try a key on that's sure to change nothing...
        (ServerKind::Api, None) => None,
    };

    if let Some(failure) = tried {
        return Err(no_way_in(&failure, mcp_server.sign_in));
    }

    connections::replace_secret(&mcp_server, &Login::of(&session), &secret).await?;

    if let Some(server) = McpServer::find(mcp_server.id).await? {
        Box::pin(expiries::begin(&server, ends)).await?;
    }

    check_again(mcp_server.id).await
}

/// Where a server sends the browser back to.
pub async fn show(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Query(returned): Query<Returned>,
) -> laravel::Result<Response> {
    let callback = Callback {
        code: returned.code,
        issuer: returned.iss,
        error: returned.error,
    };
    let (purpose, address, grant) = match sign_ins::finish(&session, user.id, &returned.state, callback).await? {
        Ok(finished) => finished,
        Err(Failed { problem, purpose }) => {
            return pages::not_added_with_problem(explain(problem), purpose);
        }
    };

    match purpose {
        Purpose::Add { name, nano_ids, origin } => {
            // Kept even if this fails, so nobody has to sign in twice...
            let secret = sign_ins::write_grant(&grant)?;
            let app = apps::at(&address.url).filter(|app| app.is_api());
            let opened = match app.and_then(|app| app.key_api.as_ref()) {
                Some(api) => apis::open_with_key(user.id, api, &grant.access_token)
                    .await?
                    .map(|(_, session)| session),
                None => {
                    connections::connect(user.id, &address, &Credential::Bearer(grant.access_token.clone())).await?
                }
            };
            let new = NewServer {
                name,
                kind: if app.is_some() {
                    ServerKind::Api
                } else {
                    ServerKind::Mcp
                },
                address: address.clone(),
                description_address: app.map(App::own_description),
                sign_in: SignIn::Oauth,
                header_name: None,
                secret: Some(secret),
                nano_ids,
                on_computers: false,
            };
            let added = connections::add(&user, &Login::of(&session), new, opened.as_ref().map_err(Clone::clone)).await;

            // Nothing here remembers it, so it shouldn't stay open there...
            if added.is_err() {
                sign_ins::end(grant, address);
            }

            let server = added?;

            if let Origin::History(service) = origin {
                work_history::begin(&server, &Login::of(&session), service).await?;
            }

            Ok(pages::added(&server, origin).into_response())
        }
        Purpose::Again { server_id, .. } => {
            // Removed while its owner was away, so nobody needs the new sign-in...
            let Some(server) = McpServer::find(server_id).await? else {
                sign_ins::end(grant, address);

                return Err(laravel::abort(404));
            };
            user.authorize(McpServerPolicy::manage, &server).await?;

            sign_ins::replace(&server, &Login::of(&session), &address, grant).await?;
            check_again(server.id).await
        }
    }
}

/// What Nanocrew is, for servers that look it up instead of registering it.
pub async fn document() -> Json<serde_json::Value> {
    let mut about = oauth::about_us(&sign_ins::redirect_address());
    about["client_id"] = format!("{}{}", laravel::config().app.url, sign_ins::DOCUMENT_PATH).into();

    Json(about)
}

pub async fn check_again(server_id: u64) -> laravel::Result<Response> {
    let server = McpServer::find_or_fail(server_id).await?;
    // The page says how it went...
    let _ = connections::check(&server).await?;

    if work_history::is_at(&server).await? {
        return Ok(redirect!(work_histories::show).into_response());
    }

    Ok(redirect!(pages::show, &server).into_response())
}

/// Send the browser to a server's own sign-in page.
pub async fn send_away(
    session: &Session,
    user_id: u64,
    address: &Address,
    purpose: Purpose,
    client: Option<TypedClient>,
    before: Option<&McpServer>,
) -> laravel::Result<Response> {
    let app_url = &laravel::config().app.url;

    // They come back to that address, and their session would be somewhere else...
    if !is_at_home() {
        return Err(refused(
            "address",
            format!("Open Nanocrew at {app_url} to sign in, because the server sends you back there."),
        ));
    }

    match sign_ins::begin(session, user_id, address, purpose, client, before).await? {
        Ok(page) => Ok(inertia::location(page)?.into_response()),
        Err(Problem::NeedsClient) => Err(refused(
            "client_id",
            "This one only lets in apps that someone registered there. Enter the details of yours.",
        )),
        Err(problem) => Err(refused("address", explain(problem))),
    }
}

/// Whether this page is open at the server's own address.
pub fn is_at_home() -> bool {
    host(&url::to("/")) == host(&laravel::config().app.url)
}

fn host(address: &str) -> Option<String> {
    let url = laravel::http::client::reqwest::Url::parse(address).ok()?;

    Some(url.authority().to_owned())
}

fn explain(problem: Problem) -> String {
    match problem {
        Problem::NeedsClient => "This server doesn't take new apps by itself.".to_owned(),
        Problem::RefusedClient { registered: true, .. } => {
            "The service doesn't accept the app that's registered for signing in any more. Whoever set that \
             up can enter a new client secret, under Apps you registered."
                .to_owned()
        }
        Problem::RefusedClient { typed: true, .. } => {
            "The server doesn't accept that client ID or secret. Sign in again with the right ones.".to_owned()
        }
        Problem::RefusedClient { typed: false, .. } => {
            "The server doesn't know Nanocrew any more. Sign in again, and it's added as a new app.".to_owned()
        }
        Problem::Other(reason) => reason,
    }
}

pub fn read_client(id: Option<String>, secret: Option<String>) -> laravel::Result<Option<TypedClient>> {
    let secret = read_secret("client_secret", secret)?;

    Ok(read_secret("client_id", id)?.map(|id| TypedClient { id, secret }))
}

pub fn read_secret(field: &'static str, text: Option<String>) -> laravel::Result<Option<String>> {
    let Some(text) = text.map(|text| text.trim().to_owned()).filter(|text| !text.is_empty()) else {
        return Ok(None);
    };

    // Spaces are fine inside a header, such as in `Token abc`...
    if text.chars().all(|c| c.is_ascii_graphic() || c == ' ') {
        Ok(Some(text))
    } else {
        Err(refused(field, "That has characters that can't be sent. Copy it again."))
    }
}
