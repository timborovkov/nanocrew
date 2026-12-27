use laravel::http::Response;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::Sometimes;

use crate::actions::connections::{self, NewServer};
use crate::actions::devices::Login;
use crate::actions::sign_ins::{self, Origin, Purpose};
use crate::actions::{spaces, work_history};
use crate::http::handlers::connection_sign_ins::{read_secret, send_away};
use crate::http::handlers::connections::{no_way_in, refused};
use crate::models::{HistoryService, McpServer, ServerKind, SignIn, User};
use crate::services::mcp::Credential;

#[laravel::input]
#[validate(authenticated)]
pub struct NewHistory {
    pub service: HistoryService,
    /// Only for a server of their own.
    #[validate(max_length(2000))]
    pub address: Option<String>,
    /// Instead of signing in.
    #[validate(max_length(8000))]
    pub secret: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct EditHistory {
    pub reports: Sometimes<bool>,
    #[validate(max_length(1000))]
    pub about: Sometimes<String>,
}

pub async fn show(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let history = work_history::of((&user).into()).await?;
    let takes_reports = match &history {
        Some(history) => work_history::takes_reports(history).await?,
        None => false,
    };
    let server = match &history {
        Some(history) => Some(connections::card(McpServer::clone(&history.mcp_server)).await?),
        None => None,
    };

    Ok(inertia::render(
        "Settings/History",
        props! {
            server => server,
            service => history.as_ref().map(|history| history.service),
            reports => history.as_ref().is_some_and(|history| history.reports),
            about => history.map(|history| history.about).unwrap_or_default(),
            takesReports => takes_reports,
            nanos => spaces::choices(&user).await?,
            redirectAddress => sign_ins::redirect_address(),
        },
    ))
}

/// Connect a service, or use the connection to it that's there already. Nothing is saved until it let us in.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(input): Valid<NewHistory>,
) -> laravel::Result<Response> {
    let service = input.service;
    let typed = input
        .address
        .as_deref()
        .map(str::trim)
        .filter(|typed| !typed.is_empty());
    let address = connections::read_address(user.id, typed.unwrap_or(service.address()))
        .await?
        .map_err(|reason| refused("address", reason))?;
    let login = Login::of(&session);
    let Some(secret) = read_secret("secret", input.secret)? else {
        if let Some(server) = work_history::connected_at(&user, &address.url).await? {
            work_history::begin(&server, &login, service).await?;

            return Ok(redirect!(show).into_response());
        }

        let purpose = Purpose::Add {
            name: service.label().to_owned(),
            nano_ids: None,
            origin: Origin::History(service),
        };

        return send_away(&session, user.id, &address, purpose, None, None).await;
    };

    let line = connections::connect(user.id, &address, &Credential::Bearer(secret.clone()))
        .await?
        .map_err(|failure| no_way_in(&failure, SignIn::Token))?;
    let new = NewServer {
        name: service.label().to_owned(),
        kind: ServerKind::Mcp,
        address,
        description_address: None,
        sign_in: SignIn::Token,
        header_name: None,
        secret: Some(secret),
        nano_ids: None,
        on_computers: false,
    };
    let server = connections::add(&user, &login, new, Ok(&line)).await?;
    work_history::begin(&server, &login, service).await?;

    Ok(redirect!(show).into_response())
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(input): Valid<EditHistory>,
) -> laravel::Result<Redirect> {
    // It may have been disconnected on another page...
    if let Some(history) = work_history::of((&user).into()).await? {
        work_history::change(
            history,
            &Login::of(&session),
            input.reports.present().copied(),
            input.about.present().map(String::as_str),
        )
        .await?;
    }

    Ok(redirect!(show))
}

/// Disconnect it. What's in it stays there.
pub async fn destroy(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    if let Some(history) = work_history::of((&user).into()).await? {
        sign_ins::remove(McpServer::clone(&history.mcp_server)).await?;
    }

    Ok(redirect!(show))
}
