use axum::http::HeaderMap;
use laravel::http::Response;
use laravel::inertia;
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;

use crate::actions::connection_names;
use crate::actions::connections::{self, NewServer};
use crate::actions::devices::Login;
use crate::actions::managed_apps::{self, Failed, Finished};
use crate::actions::sign_ins::Purpose;
use crate::http::handlers::connection_sign_ins::{check_again, is_at_home};
use crate::http::handlers::connections::{self as pages, NAME_IS_TAKEN, refused};
use crate::http::handlers::welcome;
use crate::models::{InstallPolicy, McpServer, McpServerPolicy, ServerKind, SignIn, User};
use crate::services::composio::is_id;

#[laravel::input]
#[validate(authorize(InstallPolicy::manage))]
pub struct ComposioChoice {
    /// Left out to keep the one it has, which nobody can read again.
    #[validate(max_length(500))]
    pub key: Option<String>,
    /// Whether the others on this install may connect apps with it too.
    pub shared: Option<bool>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct NewManagedApp {
    /// What Composio calls the app.
    #[validate(required, max_length(100))]
    pub app: String,
    #[validate(required, max_length(60))]
    pub name: String,
    /// The nanos that may use it. Leave out for all of them.
    #[validate(max_items(1000))]
    pub nano_ids: Option<Vec<u64>>,
}

#[laravel::query]
pub struct Returned {
    #[default]
    pub state: String,
}

pub async fn update(session: Session, Valid(input): Valid<ComposioChoice>) -> laravel::Result<Redirect> {
    let shared = input.shared.unwrap_or_default();

    if let Err(problem) = managed_apps::choose(&Login::of(&session), input.key.as_deref(), shared).await? {
        invalid!("key" => problem);
    }

    Ok(Redirect::back())
}

pub async fn destroy(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    user.authorize(InstallPolicy::manage, ()).await?;
    managed_apps::turn_off().await?;

    Ok(Redirect::back())
}

/// Send someone to sign in to an app.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    session: Session,
    headers: HeaderMap,
    Valid(input): Valid<NewManagedApp>,
) -> laravel::Result<Response> {
    if !is_id(&input.app) {
        return Err(refused("app", "There’s no app like that."));
    }

    if connection_names::is_taken((&user).into(), &input.name, None).await? {
        return Err(refused("name", NAME_IS_TAKEN));
    }

    let purpose = Purpose::Add {
        name: input.name,
        nano_ids: input.nano_ids,
        from_welcome: welcome::is_from(&headers),
    };

    send_away(&session, &user, &input.app, purpose).await
}

pub async fn sign_in_again(session: &Session, user: &User, server: &McpServer) -> laravel::Result<Response> {
    let app = managed_apps::app_of(server).ok_or_else(|| {
        refused(
            "address",
            "This can’t be signed in to again. Remove it and connect the app anew.",
        )
    })?;

    send_away(session, user, &app, Purpose::Again { server_id: server.id }).await
}

async fn send_away(session: &Session, user: &User, app: &str, purpose: Purpose) -> laravel::Result<Response> {
    let app_url = &laravel::config().app.url;

    // They come back to that address, and their session would be somewhere else...
    if !is_at_home() {
        return Err(refused(
            "address",
            format!("Open Nanocrew at {app_url} to sign in, because Composio sends you back there."),
        ));
    }

    match managed_apps::begin(session, user.id, app, purpose).await? {
        Ok(page) => Ok(inertia::location(page)?.into_response()),
        Err(problem) => Err(refused("address", problem)),
    }
}

/// Where Composio sends the browser back to.
pub async fn show(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Query(returned): Query<Returned>,
) -> laravel::Result<Response> {
    let finished = match managed_apps::finish(&session, user.id, &returned.state).await? {
        Ok(finished) => finished,
        Err(Failed { problem, purpose }) => {
            inertia::flash("problem", problem)?;

            let page = pages::not_added(purpose.as_ref());

            // So a second try starts with the same choice...
            if let Some(Purpose::Add {
                nano_ids: Some(nano_ids),
                ..
            }) = purpose
            {
                inertia::flash("nano_ids", nano_ids)?;
            }

            return Ok(page.into_response());
        }
    };

    match finished.purpose.clone() {
        Purpose::Add {
            name,
            nano_ids,
            from_welcome,
        } => {
            let server = add(&user, &session, finished, name, nano_ids).await?;

            Ok(pages::added(&server, from_welcome).into_response())
        }
        Purpose::Again { server_id } => {
            // Removed while its owner was away, so nobody needs the new sign-in...
            let Some(server) = McpServer::find(server_id).await? else {
                managed_apps::end_holder(finished.holder).await?;

                return Err(laravel::abort(404));
            };
            user.authorize(McpServerPolicy::manage, &server).await?;
            managed_apps::replace(&server, &Login::of(&session), finished).await?;

            check_again(server.id).await
        }
    }
}

async fn add(
    user: &User,
    session: &Session,
    finished: Finished,
    name: String,
    nano_ids: Option<Vec<u64>>,
) -> laravel::Result<McpServer> {
    let Finished { holder, address, .. } = finished;
    let added = async {
        let address = connections::read_address(user.id, &address)
            .await?
            .map_err(|reason| refused("address", reason))?;
        let credential = managed_apps::credential_at(user.id, &address.url).await?;
        let opened = connections::connect(user.id, &address, &credential).await?;
        let new = NewServer {
            name,
            kind: ServerKind::Mcp,
            address,
            description_address: None,
            sign_in: SignIn::Managed,
            header_name: None,
            secret: Some(managed_apps::write_holder(&holder)?),
            nano_ids,
            on_computers: false,
        };

        connections::add(user, &Login::of(session), new, opened.as_ref().map_err(Clone::clone)).await
    }
    .await;

    // Nothing here remembers it, so it shouldn't stay open there...
    if added.is_err() {
        managed_apps::end_holder(holder.clone()).await?;
    }

    added
}
