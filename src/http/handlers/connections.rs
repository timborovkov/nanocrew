use axum::http::HeaderMap;
use laravel::http::Response;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::{InvalidInput, Sometimes};

use crate::actions::connections::{self, NewServer};
use crate::actions::devices::Login;
use crate::actions::sign_ins::{self, Purpose};
use crate::actions::welcome::Step;
use crate::actions::{connection_names, managed_apps, registered_apps, spaces};
use crate::http::handlers::connection_sign_ins::{self, read_client, read_secret};
use crate::http::handlers::welcome;
use crate::models::{McpServer, McpServerPolicy, ServerKind, SignIn, User};
use crate::services::apps::APPS;
use crate::services::mcp::{Credential, Failure, read_header_name};
use crate::services::registry;

pub const NAME_IS_TAKEN: &str = "You already have a connection with this name. Pick another one.";

#[laravel::input]
#[validate(authenticated)]
pub struct NewConnection {
    /// The site's own name is used if this is empty.
    #[validate(max_length(60))]
    pub name: Option<String>,
    #[validate(required, max_length(2000))]
    pub address: String,
    pub sign_in: SignIn,
    #[validate(max_length(100))]
    pub header_name: Option<String>,
    #[validate(max_length(8000))]
    pub secret: Option<String>,
    #[validate(max_length(2000))]
    pub client_id: Option<String>,
    #[validate(max_length(2000))]
    pub client_secret: Option<String>,
    /// The nanos that may use it. Leave out for all of them.
    #[validate(max_items(1000))]
    pub nano_ids: Option<Vec<u64>>,
    /// For GitHub, whether `git` and `gh` on their computers use the token too.
    pub on_computers: Option<bool>,
}

#[laravel::input]
#[validate(authorize(McpServerPolicy::manage, route))]
pub struct EditConnection {
    #[validate(required, max_length(60))]
    pub name: Sometimes<String>,
    pub all_nanos: Sometimes<bool>,
    #[validate(max_items(1000))]
    pub nano_ids: Sometimes<Vec<u64>>,
    pub on_computers: Sometimes<bool>,
}

#[laravel::query]
pub struct Wanted {
    /// What to look for in the public list of servers.
    pub search: Option<String>,
    /// What to look for among Composio's apps. The most used ones if it's empty.
    pub managed: Option<String>,
}

pub async fn index(Authenticated(user): Authenticated<User>, Query(wanted): Query<Wanted>) -> laravel::Result<Page> {
    let user_id = user.id;

    Ok(inertia::render(
        "Settings/Connections",
        props! {
            servers => connections::cards(&user).await?,
            apps => APPS,
            // Asks someone else's server, so only when somebody searches there...
            found => inertia::optional(async move || match wanted.search {
                Some(words) => Some(registry::search(&words).await),
                None => None,
            }),
            composio => managed_apps::card(&user).await?,
            // Asks Composio, so only when somebody searches there...
            managed => inertia::optional(async move || match wanted.managed {
                Some(words) => managed_apps::search(user_id, &words).await.map(Some),
                None => Ok(None),
            }),
            nanos => spaces::choices(&user).await?,
            redirectAddress => sign_ins::redirect_address(),
            registrars => registered_apps::registrar_cards(&user).await?,
            registeredApps => registered_apps::cards(&user).await?,
            // To suggest who an app is for...
            isAlone => User::query().count().await? == 1,
        },
    ))
}

/// Connect a server. Nothing is saved until it let us in.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    session: Session,
    headers: HeaderMap,
    Valid(input): Valid<NewConnection>,
) -> laravel::Result<Response> {
    let address = connections::read_address(user.id, &input.address)
        .await?
        .map_err(|reason| refused("address", reason))?;
    let name = input.name.unwrap_or_else(|| address.host.clone());

    if connection_names::is_taken((&user).into(), &name, None).await? {
        return Err(refused("name", NAME_IS_TAKEN));
    }

    if input.sign_in == SignIn::Oauth {
        let purpose = Purpose::Add {
            name,
            nano_ids: input.nano_ids,
            from_welcome: welcome::is_from(&headers),
        };
        let client = read_client(input.client_id, input.client_secret)?;

        return connection_sign_ins::send_away(&session, user.id, &address, purpose, client, None).await;
    }

    let WayIn { secret, header_name } = read_way_in(input.sign_in, input.header_name, input.secret)?;
    let credential = match (secret.clone(), header_name.clone()) {
        (Some(secret), Some(name)) => Credential::Header(name, secret),
        (Some(secret), None) => Credential::Bearer(secret),
        _ => Credential::None,
    };
    let line = connections::connect(user.id, &address, &credential)
        .await?
        .map_err(|failure| no_way_in(&failure, input.sign_in))?;
    let new = NewServer {
        name,
        kind: ServerKind::Mcp,
        address,
        description_address: None,
        sign_in: input.sign_in,
        header_name,
        secret,
        nano_ids: input.nano_ids,
        on_computers: input.on_computers.unwrap_or_default(),
    };
    let server = connections::add(&user, &Login::of(&session), new, Ok(&line)).await?;

    Ok(added(&server, welcome::is_from(&headers)).into_response())
}

/// Where people go once something is connected: its own page, or back to the welcome.
pub fn added(server: &McpServer, from_welcome: bool) -> Redirect {
    welcome::back(from_welcome, Step::Apps, redirect!(show, server))
}

/// Where a sign-in ends that didn't work out.
fn not_added(purpose: Option<&Purpose>) -> Redirect {
    let from_welcome = matches!(purpose, Some(Purpose::Add { from_welcome: true, .. }));

    welcome::back(from_welcome, Step::Apps, redirect!(index))
}

/// Flash what went wrong and the nanos picked before sending someone back to try again.
pub fn not_added_with_problem(problem: impl Into<String>, purpose: Option<Purpose>) -> laravel::Result<Response> {
    inertia::flash("problem", problem.into())?;

    let page = not_added(purpose.as_ref());

    // So a second try starts with the same choice...
    if let Some(Purpose::Add {
        nano_ids: Some(nano_ids),
        ..
    }) = purpose
    {
        inertia::flash("nano_ids", nano_ids)?;
    }

    Ok(page.into_response())
}

#[laravel::query]
pub struct LookedAt {
    /// The tool whose text is on screen.
    pub tool: Option<u64>,
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    mcp_server: McpServer,
    Query(looked_at): Query<LookedAt>,
) -> laravel::Result<Page> {
    user.authorize(McpServerPolicy::manage, &mcp_server).await?;

    let server = mcp_server.clone();
    let registrar = match registered_apps::registrar_at(&server.address).await? {
        Some(registrar) => Some(registered_apps::registrar_card(&user, registrar).await?),
        None => None,
    };

    Ok(inertia::render(
        "Settings/Connection",
        props! {
            tools => connections::tool_cards(&mcp_server).await?,
            // It can be long, so only for the tool someone looks at...
            toolText => inertia::optional(async move || match looked_at.tool {
                Some(id) => connections::tool_text(&server, id).await,
                None => Ok(None),
            }),
            nanos => spaces::choices(&user).await?,
            server => connections::card(mcp_server).await?,
            redirectAddress => sign_ins::redirect_address(),
            // The company it's from, if that only lets in registered apps...
            registrar => registrar,
            isAlone => User::query().count().await? == 1,
        },
    ))
}

/// Rename a server, or choose who may use it. Only what changed is sent.
pub async fn update(
    mcp_server: McpServer,
    session: Session,
    Valid(input): Valid<EditConnection>,
) -> laravel::Result<Redirect> {
    if let Some(name) = input.name.present()
        && !connections::rename(&mcp_server, name).await?
    {
        return Err(refused("name", NAME_IS_TAKEN));
    }

    if let Some(all_nanos) = input.all_nanos.present() {
        let nano_ids = input.nano_ids.present().map(Vec::as_slice).unwrap_or_default();
        connections::share(&mcp_server, &Login::of(&session), *all_nanos, nano_ids).await?;
    }

    if let Some(on_computers) = input.on_computers.present() {
        connections::use_on_computers(&mcp_server, &Login::of(&session), *on_computers).await?;
    }

    Ok(redirect!(show, &mcp_server))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, mcp_server: McpServer) -> laravel::Result<Redirect> {
    user.authorize(McpServerPolicy::manage, &mcp_server).await?;

    sign_ins::remove(mcp_server).await?;

    Ok(redirect!(index))
}

/// What to send to a server that wants a token or a header.
pub struct WayIn {
    pub header_name: Option<String>,
    pub secret: Option<String>,
}

pub fn read_way_in(sign_in: SignIn, header_name: Option<String>, secret: Option<String>) -> laravel::Result<WayIn> {
    let secret = match sign_in {
        SignIn::None => None,
        SignIn::Managed => return Err(refused("sign_in", "Pick the app from Composio's list instead.")),
        _ => Some(read_secret("secret", secret)?.ok_or_else(|| refused("secret", "Enter it to connect."))?),
    };
    let header_name = match sign_in {
        SignIn::Header => Some(
            read_header_name(&header_name.unwrap_or_default())
                .ok_or_else(|| refused("header_name", "That header can't be used. A usual one is X-Api-Key."))?
                .to_string(),
        ),
        _ => None,
    };

    Ok(WayIn { header_name, secret })
}

/// Say why a server didn't let us in, next to the field that would fix it.
pub fn no_way_in(failure: &Failure, sign_in: SignIn) -> laravel::Error {
    match (failure, sign_in) {
        (Failure::NeedsSignIn, SignIn::None) => refused("sign_in", "This server wants you to sign in. Choose how."),
        (Failure::NeedsSignIn, _) => refused("secret", "That didn't work. Check it and try again."),
        (Failure::NeedsMore(_), SignIn::None) => {
            refused("sign_in", "This server doesn't let everyone in. Choose how to sign in.")
        }
        (Failure::NeedsMore(_), _) => refused("secret", "That isn't allowed to use this server."),
        (failure, _) => refused("address", failure.explain_unnamed()),
    }
}

pub fn refused(field: &'static str, message: impl Into<String>) -> laravel::Error {
    InvalidInput::new().with(field, message.into()).into()
}
