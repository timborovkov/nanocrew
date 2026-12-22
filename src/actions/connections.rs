use std::collections::HashMap;

use laravel::db;
use laravel::model::{create, update};
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::Value;

use crate::actions::sign_ins;
use crate::ai::chosen_model::is_install_owner;
use crate::config::services::Connections as Settings;
use crate::models::{McpServer, McpTool, Nano, Review, SignIn, ToolRule, User};
use crate::services::addresses::{Address, NEEDS_HTTPS, NOT_YOURS};
use crate::services::mcp::schemas::{self, Offered};
use crate::services::mcp::{Credential, Failure, Session};

const OWN_NETWORK_IS_OFF: &str = "That address is on this server's own network. To use those, set \
                                  CONNECTIONS_ON_OWN_NETWORK=true in Nanocrew's settings file and restart.";

/// A connected server as its owner sees it. Its secret never leaves the server.
#[derive(Serialize)]
pub struct ServerCard {
    id: u64,
    name: String,
    address: String,
    host: String,
    sign_in: SignIn,
    header_name: Option<String>,
    needs_sign_in: bool,
    problem: Option<String>,
    all_nanos: bool,
    nano_ids: Vec<u64>,
    /// How many tools nanos may use.
    tools: usize,
    /// How many tools are new or changed.
    to_review: usize,
}

#[derive(Serialize)]
pub struct ToolCard {
    id: u64,
    name: String,
    description: String,
    inputs: Vec<InputCard>,
    read_only: bool,
    rule: ToolRule,
    review: Review,
    problem: Option<String>,
    /// Sent back with a choice, so it only counts for what its owner saw.
    fingerprint: String,
}

#[derive(Serialize)]
struct InputCard {
    name: String,
    description: String,
    required: bool,
}

/// What a chat needs to describe calls to connected servers.
#[derive(Serialize)]
pub struct Label {
    slug: String,
    name: String,
    /// The tools its owner hasn't looked at since they appeared or changed, as models call them.
    to_review: HashMap<String, Review>,
}

/// A server someone wants to connect.
pub struct NewServer {
    pub name: String,
    pub address: Address,
    pub sign_in: SignIn,
    pub header_name: Option<String>,
    /// As it's saved: a token, a header's value or a sign-in.
    pub secret: Option<String>,
}

pub async fn cards(user_id: u64) -> laravel::Result<Vec<ServerCard>> {
    let mut cards = Vec::new();

    for server in servers(user_id).await? {
        cards.push(card(server).await?);
    }

    Ok(cards)
}

pub async fn card(server: McpServer) -> laravel::Result<ServerCard> {
    let tools = tools_of(&server).await?;
    let nanos = server.nanos().get().await?;

    Ok(ServerCard {
        host: Address::parse_exact(&server.address, true).map_or_else(|_| String::new(), |address| address.host),
        nano_ids: nanos.iter().map(|nano| nano.id).collect(),
        tools: tools.iter().filter(|tool| tool.is_usable()).count(),
        to_review: tools
            .iter()
            .filter(|tool| tool.is_usable() && tool.review() != Review::Seen)
            .count(),
        id: server.id,
        name: server.name,
        address: server.address,
        sign_in: server.sign_in,
        header_name: server.header_name,
        needs_sign_in: server.needs_sign_in,
        problem: server.problem,
        all_nanos: server.all_nanos,
    })
}

/// The tools a server has today. The ones that say they only read come first.
pub async fn tool_cards(server: &McpServer) -> laravel::Result<Vec<ToolCard>> {
    let mut tools = tools_of(server).await?;
    tools.sort_by_key(|tool| (tool.review() == Review::Seen, !tool.read_only, tool.name.clone()));

    Ok(tools
        .into_iter()
        .map(|tool| ToolCard {
            review: tool.review(),
            inputs: inputs(&tool.input_schema),
            id: tool.id,
            name: tool.name,
            description: tool.description,
            read_only: tool.read_only,
            rule: tool.rule,
            problem: tool.problem,
            fingerprint: tool.fingerprint,
        })
        .collect())
}

fn inputs(schema: &Value) -> Vec<InputCard> {
    let is_required = |name: &str| {
        let required = schema.get("required").and_then(Value::as_array);
        required.is_some_and(|names| names.iter().any(|required| required == name))
    };

    schema
        .get("properties")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .map(|(name, input)| InputCard {
            name: name.clone(),
            description: input
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            required: is_required(name),
        })
        .collect()
}

pub async fn labels(user_id: u64) -> laravel::Result<Vec<Label>> {
    let mut labels = Vec::new();

    for server in servers(user_id).await? {
        let tools = tools_of(&server).await?;

        labels.push(Label {
            to_review: tools
                .iter()
                .filter(|tool| tool.review() != Review::Seen)
                .map(|tool| (schemas::model_name(&server.slug, &tool.name), tool.review()))
                .collect(),
            slug: server.slug,
            name: server.name,
        });
    }

    Ok(labels)
}

pub async fn servers(user_id: u64) -> laravel::Result<Vec<McpServer>> {
    McpServer::query()
        .filter(McpServer::user_id.eq(user_id))
        .order_by(McpServer::id.asc())
        .get()
        .await
}

pub async fn tools_of(server: &McpServer) -> laravel::Result<Vec<McpTool>> {
    McpTool::query()
        .filter(McpTool::mcp_server_id.eq(server.id))
        .filter(McpTool::offered.eq(true))
        .order_by(McpTool::id.asc())
        .get()
        .await
}

/// Read an address someone typed, held to where they may go today.
pub async fn read_address(user_id: u64, address: &str) -> laravel::Result<Result<Address, &'static str>> {
    let is_owner = is_install_owner(user_id).await?;
    let trusted = is_owner && laravel::config().section::<Settings>().own_network;

    Ok(Address::parse_exact(address, trusted).map_err(|reason| match reason {
        NOT_YOURS if is_owner => OWN_NETWORK_IS_OFF,
        NEEDS_HTTPS if is_owner && !trusted => "Use an address that starts with https://.",
        reason => reason,
    }))
}

/// Save a server that let us in, with the tools it has. Its owner just chose it, so those count as seen.
pub async fn add(user: &User, new: NewServer, opened: Result<&Session, Failure>) -> laravel::Result<McpServer> {
    let secret = new.secret.as_deref().map(laravel::crypt::encrypt_string).transpose()?;

    let server = db::transaction(async |_tx| {
        create!(McpServer {
            user: user,
            slug: free_slug(user.id, &new.name).await?,
            name: new.name,
            address: new.address.url,
            sign_in: new.sign_in,
            header_name: new.header_name,
            encrypted_secret: secret,
            all_nanos: true,
            needs_sign_in: false,
            version: new_version(),
        })
        .await
    })
    .await?;

    record(&server, opened).await?;

    Ok(server)
}

async fn free_slug(user_id: u64, name: &str) -> laravel::Result<String> {
    let wanted = schemas::slug(name);
    let taken: Vec<String> = servers(user_id).await?.into_iter().map(|server| server.slug).collect();
    let mut slug = wanted.clone();
    let mut number = 2;

    while taken.contains(&slug) {
        slug = format!("{wanted}_{number}");
        number += 1;
    }

    Ok(slug)
}

/// Use a new secret for a server, and start over with whether it works.
pub async fn replace_secret(server: &McpServer, secret: &str) -> laravel::Result<()> {
    McpServer::query()
        .filter(McpServer::id.eq(server.id))
        .update()
        .encrypted_secret(Some(laravel::crypt::encrypt_string(secret)?))
        .version(new_version())
        .needs_sign_in(false)
        .problem(None::<String>)
        .await?;

    Ok(())
}

fn new_version() -> String {
    laravel::str::uuid7().to_string()
}

/// Connect to a saved server, renewing its sign-in if it has to.
pub async fn open(server: &McpServer) -> laravel::Result<Result<Session, Failure>> {
    let address = match read_address(server.user_id, &server.address).await? {
        Ok(address) => address,
        Err(reason) => return Ok(Err(Failure::Address(reason))),
    };
    let credential = match sign_ins::credential(server, &address, None).await? {
        Ok(credential) => credential,
        Err(failure) => return Ok(Err(failure)),
    };
    let opened = Session::open(&address, &credential).await;

    // It may have ended early, or on another clock...
    if let (Err(Failure::NeedsSignIn), SignIn::Oauth, Credential::Bearer(rejected)) =
        (&opened, server.sign_in, &credential)
    {
        return Ok(match sign_ins::credential(server, &address, Some(rejected)).await? {
            Ok(credential) => Session::open(&address, &credential).await,
            Err(failure) => Err(failure),
        });
    }

    Ok(opened)
}

/// Connect to a server and remember what came of it.
pub async fn check(server: &McpServer) -> laravel::Result<Result<Session, Failure>> {
    let opened = open(server).await?;
    record(server, opened.as_ref().map_err(Clone::clone)).await?;

    Ok(opened)
}

/// Remember whether a server works, and which tools it has.
pub async fn record(server: &McpServer, opened: Result<&Session, Failure>) -> laravel::Result<()> {
    let failure = opened.as_ref().err();
    let more = match failure {
        Some(Failure::NeedsMore(Some(scope))) => Some(scope.clone()),
        _ => server.scope.clone(),
    };

    // A sign-in that was replaced meanwhile says nothing about the new one...
    let updated = McpServer::query()
        .filter(McpServer::id.eq(server.id))
        .filter(McpServer::version.eq(&server.version))
        .update()
        .needs_sign_in(failure == Some(&Failure::NeedsSignIn))
        .problem(failure.map(|failure| failure.explain(&server.name)))
        .scope(more)
        .checked_at(Some(laravel::now().timestamp()))
        .await?;

    match opened {
        Ok(session) if updated == 1 => keep_tools(server.id, &session.tools).await,
        _ => Ok(()),
    }
}

/// Save the tools a server has now. New ones and ones that changed ask first, until their owner
/// has looked at them.
pub async fn keep_tools(server_id: u64, offered: &[Offered]) -> laravel::Result<()> {
    db::transaction(async |_tx| {
        let Some(mut server) = McpServer::find(server_id).await? else {
            return Ok(());
        };
        let is_first = server.listed_at.is_none();
        let known = McpTool::query()
            .filter(McpTool::mcp_server_id.eq(server_id))
            .get()
            .await?;
        let now: Timestamp = laravel::now().timestamp();

        for tool in offered {
            let problem = tool.problem.map(str::to_owned);

            match known.iter().find(|known| known.name == tool.name) {
                Some(known) if known.fingerprint == tool.fingerprint => {
                    McpTool::query()
                        .filter(McpTool::id.eq(known.id))
                        .update()
                        .offered(true)
                        .read_only(tool.read_only)
                        .problem(problem)
                        .await?;
                }
                Some(known) => {
                    McpTool::query()
                        .filter(McpTool::id.eq(known.id))
                        .update()
                        .offered(true)
                        .read_only(tool.read_only)
                        .problem(problem)
                        .description(tool.description.clone())
                        .input_schema(tool.input_schema.clone())
                        .fingerprint(tool.fingerprint.clone())
                        .changed_at(now)
                        .await?;
                }
                None => {
                    create!(McpTool {
                        mcp_server_id: server_id,
                        name: tool.name.clone(),
                        description: tool.description.clone(),
                        input_schema: tool.input_schema.clone(),
                        read_only: tool.read_only,
                        problem: problem,
                        fingerprint: tool.fingerprint.clone(),
                        approved_fingerprint: is_first.then(|| tool.fingerprint.clone()),
                        rule: ToolRule::Default,
                        offered: true,
                        changed_at: now,
                    })
                    .await?;
                }
            }
        }

        for gone in known
            .iter()
            .filter(|known| !offered.iter().any(|tool| tool.name == known.name))
        {
            let query = McpTool::query().filter(McpTool::id.eq(gone.id));

            // A rule someone set still counts if the tool comes back...
            if gone.rule == ToolRule::Default {
                query.delete().await?;
            } else {
                query.update().offered(false).await?;
            }
        }

        update!(server { listed_at: Some(now) }).await
    })
    .await
}

pub async fn rename(server: &McpServer, name: &str) -> laravel::Result<()> {
    McpServer::query()
        .filter(McpServer::id.eq(server.id))
        .update()
        .name(name)
        .await?;

    Ok(())
}

/// Choose which nanos may use a server.
pub async fn share(server: &McpServer, all_nanos: bool, nano_ids: &[u64]) -> laravel::Result<()> {
    // Only their own...
    let nanos = Nano::query()
        .filter(Nano::user_id.eq(server.user_id))
        .filter(Nano::id.is_in(nano_ids.to_vec()))
        .get()
        .await?;
    let nano_ids: Vec<u64> = nanos.into_iter().map(|nano| nano.id).collect();

    db::transaction(async |_tx| {
        McpServer::query()
            .filter(McpServer::id.eq(server.id))
            .update()
            .all_nanos(all_nanos)
            .await?;
        server.nanos().sync(&nano_ids).await
    })
    .await?;

    Ok(())
}

pub async fn may_use(nano: &Nano, server: &McpServer) -> laravel::Result<bool> {
    if server.user_id != nano.user_id {
        return Ok(false);
    }

    Ok(server.all_nanos || server.nanos().query().filter(Nano::id.eq(nano.id)).exists().await?)
}

/// Set the rule for tools as their owner saw them, or only note that they were seen.
///
/// Returns false, and changes nothing, if one of them has changed since.
pub async fn review(server: &McpServer, seen: &[(u64, String)], rule: Option<ToolRule>) -> laravel::Result<bool> {
    let tools = tools_of(server).await?;
    let still_the_same = seen.iter().all(|(id, fingerprint)| {
        tools
            .iter()
            .any(|tool| tool.id == *id && tool.fingerprint == *fingerprint)
    });

    if !still_the_same {
        return Ok(false);
    }

    db::transaction(async |_tx| {
        for (id, fingerprint) in seen {
            let tool = McpTool::query()
                .filter(McpTool::id.eq(*id))
                .filter(McpTool::fingerprint.eq(fingerprint));
            let tool = tool.update().approved_fingerprint(Some(fingerprint.clone()));

            match rule {
                Some(rule) => tool.rule(rule).await?,
                None => tool.await?,
            };
        }

        Ok(())
    })
    .await?;

    Ok(true)
}
