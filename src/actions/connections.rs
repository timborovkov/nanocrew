use std::collections::{HashMap, HashSet};

use laravel::db::{self, Json};
use laravel::model::{create, update};
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::Value;

use crate::actions::audit;
use crate::actions::devices::Login;
use crate::actions::expiries::{self, End};
use crate::actions::{
    apis, connection_names, github_access, managed_apps, registered_apps, sign_ins, spaces, tool_places, unread_tools,
};
use crate::config::services::Connections as Settings;
use crate::models::{
    About, Did, McpServer, McpTool, Nano, Person, Review, ServerKind, SignIn, ToolFacts, ToolRule, User,
};
use crate::services::addresses::{Address, NEEDS_HTTPS, NOT_YOURS};
use crate::services::approvals::Connected;
use crate::services::apps;
use crate::services::feed::Feed;
use crate::services::mcp::gmail::{Attachments, Gmail};
use crate::services::mcp::schemas::{self, Offered};
use crate::services::mcp::{Credential, Failure, Session, json_schema};

/// How old a list of tools may be when a run starts, in seconds.
const MAX_AGE: i64 = 60 * 60;
const OWN_NETWORK_IS_OFF: &str = "That address is on this server's own network. To use those, set \
                                  CONNECTIONS_ON_OWN_NETWORK=true in Nanocrew's settings file and restart.";

/// What a sign-in may ask for in all.
const MAX_SCOPE_BYTES: usize = 2000;

/// A connected server as its owner sees it. Its secret never leaves the server.
#[derive(Serialize)]
pub struct ServerCard {
    pub id: u64,
    kind: ServerKind,
    description_address: Option<String>,
    name: String,
    address: String,
    host: String,
    sign_in: SignIn,
    header_name: Option<String>,
    needs_sign_in: bool,
    problem: Option<String>,
    /// Whether its key failed a few times in a row.
    failing: bool,
    /// When its token ends, if that's known.
    end: Option<End>,
    all_nanos: bool,
    nano_ids: Vec<u64>,
    /// Whether its token also signs in `git` and `gh`. Nothing, if it can't.
    on_computers: Option<bool>,
    /// How many tools nanos may use.
    tools: usize,
    /// How many tools are new or changed.
    to_review: usize,
    /// What Composio calls the app, if it goes through there.
    managed_app: Option<String>,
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
    /// Whether some nano can't use it, because its connections have more tools than it has room for.
    left_out: bool,
    /// Whether nanos get text about it that isn't here.
    says_more: bool,
    /// Everything nanos are told about its inputs, if that's more, while its owner hasn't looked at it.
    unread_inputs: Option<Value>,
    /// Sent back with a choice, so it only counts for what its owner saw.
    fingerprint: String,
}

#[derive(Serialize)]
struct InputCard {
    name: String,
    description: String,
    required: bool,
}

/// Everything a model is told about a tool, to the letter.
#[derive(Serialize)]
pub struct ToolText {
    id: u64,
    name: String,
    description: String,
    inputs: Value,
}

/// What a chat needs to describe calls to connected servers.
#[derive(Serialize)]
pub struct Label {
    id: u64,
    slug: String,
    name: String,
    /// The app from our list that it is, or what Composio calls it if it goes through there.
    pub app: Option<String>,
    needs_sign_in: bool,
    /// The tools its owner hasn't looked at since they appeared or changed, as models call them.
    to_review: HashMap<String, Review>,
}

/// A server someone wants to connect.
pub struct NewServer {
    pub name: String,
    pub kind: ServerKind,
    pub address: Address,
    /// Where an API is described, if that wasn't pasted.
    pub description_address: Option<String>,
    pub sign_in: SignIn,
    pub header_name: Option<String>,
    /// As it's saved: a token, a header's value or a sign-in.
    pub secret: Option<String>,
    /// The nanos that may use it. All of them, also later ones, if there's no list.
    pub nano_ids: Option<Vec<u64>>,
    /// Whether to also sign in `git` and `gh` with it, where that's possible.
    pub on_computers: bool,
}

pub async fn cards(person: impl Into<Person>) -> laravel::Result<Vec<ServerCard>> {
    let servers = servers(person).await?;
    let mut tools = facts_of(&servers).await?;
    let mut cards = Vec::new();

    for server in servers {
        let tools = tools.remove(&server.id).unwrap_or_default();
        cards.push(card_with(server, &tools).await?);
    }

    Ok(cards)
}

pub async fn card(server: McpServer) -> laravel::Result<ServerCard> {
    let mut tools = facts_of(std::slice::from_ref(&server)).await?;
    let tools = tools.remove(&server.id).unwrap_or_default();

    card_with(server, &tools).await
}

async fn card_with(server: McpServer, tools: &[ToolFacts]) -> laravel::Result<ServerCard> {
    let nanos = server.nanos().get().await?;
    let end = match server.expires_at {
        Some(at) => End::of(
            &User::find_or_fail(server.user_id).await?,
            Some(at),
            server.expires_typed,
        ),
        None => None,
    };

    Ok(ServerCard {
        host: Address::parse_exact(&server.address, true).map_or_else(|_| String::new(), |address| address.host),
        nano_ids: nanos.iter().map(|nano| nano.id).collect(),
        tools: tools.iter().filter(|tool| tool.is_usable()).count(),
        to_review: tools
            .iter()
            .filter(|tool| tool.is_usable() && tool.review() != Review::Seen)
            .count(),
        on_computers: github_access::is_possible(&server).then_some(server.on_computers),
        managed_app: managed_apps::app_of(&server),
        id: server.id,
        kind: server.kind,
        description_address: server.description_address,
        name: server.name,
        address: server.address,
        sign_in: server.sign_in,
        header_name: server.header_name,
        needs_sign_in: server.needs_sign_in,
        problem: server.problem,
        failing: expiries::is_failing(server.key_failures),
        end,
        all_nanos: server.all_nanos,
    })
}

/// The tools a server has today. The ones that say they only read come first.
pub async fn tool_cards(server: &McpServer) -> laravel::Result<Vec<ToolCard>> {
    let mut tools = tools_of(server).await?;
    let left_out = left_out(server).await?;
    tools.sort_by_key(|tool| (tool.review() == Review::Seen, !tool.read_only, tool.name.clone()));

    Ok(tools
        .into_iter()
        .map(|tool| {
            let says_more = tool.problem.is_none() && json_schema::says_more(&tool.name, &tool.input_schema);

            ToolCard {
                review: tool.review(),
                read_only: tool.read_only && !apps::is_costly(&server.address, &tool.name),
                rule: rule_of(server, &tool.name, tool.rule),
                inputs: inputs(&tool.input_schema),
                left_out: left_out.contains(&tool.id),
                says_more,
                unread_inputs: (says_more && tool.review() != Review::Seen).then_some(tool.input_schema),
                id: tool.id,
                name: tool.name,
                description: tool.description,
                problem: tool.problem,
                fingerprint: tool.fingerprint,
            }
        })
        .collect())
}

pub async fn tool_text(server: &McpServer, tool_id: u64) -> laravel::Result<Option<ToolText>> {
    let tools = tools_of(server).await?;

    Ok(tools.into_iter().find(|tool| tool.id == tool_id).map(|tool| ToolText {
        id: tool.id,
        name: schemas::model_name(&server.slug, &tool.name),
        description: describe(server, &tool),
        inputs: tool.input_schema,
    }))
}

/// A tool's description as models get it.
pub fn describe(server: &McpServer, tool: &McpTool) -> String {
    format!("From {}: {}", server.name, tool.description)
}

/// The tools of a server that at least one nano has no room for.
async fn left_out(server: &McpServer) -> laravel::Result<HashSet<u64>> {
    let nanos = spaces::nanos_of(server).await?;
    let mut offers = Vec::new();

    for other in servers(server).await? {
        let chosen: Vec<u64> = other.nanos().get().await?.into_iter().map(|nano| nano.id).collect();
        let tools: Vec<McpTool> = usable_tools(&other).await?;

        offers.push((other, chosen, tools));
    }

    let mut seen: HashSet<Vec<u64>> = HashSet::new();
    let mut left_out = HashSet::new();

    for nano in nanos {
        let (ids, tools): (Vec<_>, Vec<_>) = offers
            .iter()
            .filter(|(other, chosen, _)| other.all_nanos || chosen.contains(&nano.id))
            .map(|(other, _, tools)| (other.id, tools.clone()))
            .unzip();

        // Most nanos have the same connections...
        if !seen.insert(ids.clone()) {
            continue;
        }

        let places = tool_places::share_out(&tools, |_, _| false);

        if let Some(index) = ids.iter().position(|id| *id == server.id) {
            let without = tools[index].iter().zip(&places[index]).filter(|(_, place)| !**place);
            left_out.extend(without.map(|(tool, _)| tool.id));
        }
    }

    Ok(left_out)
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

pub async fn labels(person: impl Into<Person>) -> laravel::Result<Vec<Label>> {
    let servers = servers(person).await?;
    let tools = facts_of(&servers).await?;
    let labels = servers.into_iter().map(|server| {
        let tools = tools.get(&server.id).map_or(&[][..], Vec::as_slice);

        Label {
            to_review: tools
                .iter()
                .filter(|tool| tool.review() != Review::Seen)
                .map(|tool| (schemas::model_name(&server.slug, &tool.name), tool.review()))
                .collect(),
            id: server.id,
            app: apps::at(&server.address).map(|app| app.id.to_owned()).or_else(|| {
                let slug = managed_apps::app_of(&server)?;

                Some(apps::at_composio(&slug).map_or(slug, |app| app.id.to_owned()))
            }),
            slug: server.slug,
            name: server.name,
            needs_sign_in: server.needs_sign_in,
        }
    });

    Ok(labels.collect())
}

pub async fn servers(person: impl Into<Person>) -> laravel::Result<Vec<McpServer>> {
    McpServer::query()
        .filter(McpServer::user_id.eq(person.into().id()))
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

/// What these servers have, by the server's id.
async fn facts_of(servers: &[McpServer]) -> laravel::Result<HashMap<u64, Vec<ToolFacts>>> {
    let mut of_each: HashMap<u64, Vec<ToolFacts>> = HashMap::new();

    if servers.is_empty() {
        return Ok(of_each);
    }

    let ids: Vec<u64> = servers.iter().map(|server| server.id).collect();
    let tools: Vec<ToolFacts> = db::table("mcp_tools")
        .select([
            "id",
            "mcp_server_id",
            "name",
            "operation",
            "problem",
            "fingerprint",
            "approved_fingerprint",
            "rule",
        ])
        .filter(db::col("mcp_server_id").is_in(ids))
        .filter(db::col("offered").eq(true))
        .order_by(db::col("id").asc())
        .get()
        .await?;

    for tool in tools {
        of_each.entry(tool.mcp_server_id).or_default().push(tool);
    }

    Ok(of_each)
}

pub async fn usable_tools(server: &McpServer) -> laravel::Result<Vec<McpTool>> {
    Ok(tools_of(server).await?.into_iter().filter(McpTool::is_usable).collect())
}

/// The servers a nano may use when it works for this person, as in `may_use`.
pub async fn servers_for(nano: &Nano, person: impl Into<Person>) -> laravel::Result<Vec<McpServer>> {
    let nano_id = nano.id;

    McpServer::query()
        .filter(McpServer::user_id.eq(person.into().id()))
        .filter(db::raw!(
            "(mcp_servers.all_nanos OR mcp_servers.id IN \
            (SELECT mcp_server_id FROM mcp_server_nano WHERE nano_id = {nano_id}))"
        ))
        .order_by(McpServer::id.asc())
        .get()
        .await
}

/// What this person's connections have for a nano now, by the name models use, blocked tools included.
/// `Standing::decide` says which of them it may use.
pub async fn connected_tools(nano: &Nano, person: impl Into<Person>) -> laravel::Result<HashMap<String, Connected>> {
    let servers = servers_for(nano, person).await?;
    let mut tools = facts_of(&servers).await?;
    let mut connected = HashMap::new();

    for server in &servers {
        for tool in tools.remove(&server.id).unwrap_or_default() {
            if tool.problem.is_none() {
                connected.insert(
                    schemas::model_name(&server.slug, &tool.name),
                    connected_tool(server, tool),
                );
            }
        }
    }

    Ok(connected)
}

/// What someone chose for a tool. One that costs money asks in every mode, until they always allow it.
fn rule_of(server: &McpServer, name: &str, rule: ToolRule) -> ToolRule {
    match rule {
        ToolRule::Default if apps::is_costly(&server.address, name) => ToolRule::Ask,
        rule => rule,
    }
}

fn connected_tool(server: &McpServer, tool: ToolFacts) -> Connected {
    Connected {
        rule: rule_of(server, &tool.name, tool.rule),
        review: tool.review(),
        server_id: server.id,
        server: server.name.clone(),
        tool_id: tool.id,
        tool: tool.name,
        fingerprint: tool.fingerprint,
        is_news: false,
        lent_to: None,
        operation: tool.operation.map(|Json(operation)| operation),
    }
}

/// Read an address someone typed, held to where they may go today.
pub async fn read_address(user_id: u64, address: &str) -> laravel::Result<Result<Address, &'static str>> {
    // Nobody typed in the addresses of a company in our own list...
    let is_ours = registered_apps::registrar_at(address).await?.is_some() && allows_own_network();

    read_with(user_id, |trusted| Address::parse_exact(address, trusted || is_ours)).await
}

fn allows_own_network() -> bool {
    laravel::config().section::<Settings>().own_network
}

/// The same, for whoever reads the address. It hears whether their own network is allowed.
pub async fn read_with(
    user_id: u64,
    read: impl FnOnce(bool) -> Result<Address, &'static str>,
) -> laravel::Result<Result<Address, &'static str>> {
    let is_owner = User::runs_install(user_id).await?;
    let trusted = is_owner && allows_own_network();

    Ok(read(trusted).map_err(|reason| advise(reason, is_owner, trusted)))
}

/// The person who set this up can do something about an address that isn't allowed.
fn advise(reason: &'static str, is_owner: bool, trusted: bool) -> &'static str {
    match reason {
        NOT_YOURS if is_owner => OWN_NETWORK_IS_OFF,
        NEEDS_HTTPS if is_owner && !trusted => "Use an address that starts with https://.",
        reason => reason,
    }
}

/// Connect to an address for someone. What it says when that fails is for them.
pub async fn connect(
    user_id: u64,
    address: &Address,
    credential: &Credential,
) -> laravel::Result<Result<Session, Failure>> {
    match Session::open(address, credential).await {
        Err(Failure::Address(reason)) => {
            let is_owner = User::runs_install(user_id).await?;
            let trusted = is_owner && allows_own_network();

            Ok(Err(Failure::Address(advise(reason, is_owner, trusted))))
        }
        Ok(session) => {
            let session = with_attachments(user_id, address, credential, session).await?;

            Ok(match apps::at(&address.url).and_then(|app| app.key_check) {
                // Some work without a key too, and then there's none to check...
                Some(check) if !matches!(credential, Credential::None) => session.with_key_checked(check).await,
                _ => Ok(session),
            })
        }
        failed => Ok(failed),
    }
}

/// Have a connection to Gmail also bring the files that come with mails, which Google's server can't.
async fn with_attachments(
    user_id: u64,
    address: &Address,
    credential: &Credential,
    session: Session,
) -> laravel::Result<Session> {
    let gmail = laravel::resolve::<Gmail>().await?;

    if address.url != gmail.server {
        return Ok(session);
    }

    let api = read_address(user_id, &gmail.api).await?;
    let attachments = api
        .map_err(Failure::Address)
        .and_then(|api| Attachments::new(&api, credential.clone()));

    Ok(match attachments {
        Ok(attachments) => session.with_attachments(attachments),
        Err(_) => session,
    })
}

/// Save a server that let us in, with the tools it has.
///
/// It gets a number behind its name if that was taken while its owner was signing in.
pub async fn add(
    user: &User,
    login: &Login,
    new: NewServer,
    opened: Result<&Session, Failure>,
) -> laravel::Result<McpServer> {
    let secret = new.secret.as_deref().map(laravel::crypt::encrypt_string).transpose()?;

    // Both at once, so a nano that wasn't picked never gets to use it in between...
    let server = login
        .transaction(async || {
            let server = create!(McpServer {
                user: user,
                slug: connection_names::free_slug(user.into(), &new.name).await?,
                name: connection_names::free_name(user.into(), new.name).await?,
                kind: new.kind,
                address: new.address.url,
                description_address: new.description_address,
                sign_in: new.sign_in,
                header_name: new.header_name,
                encrypted_secret: secret,
                all_nanos: new.nano_ids.is_none(),
                on_computers: new.on_computers,
                needs_sign_in: false,
                version: new_version(),
            })
            .await?;
            let nano_ids = own_nanos(user, &new.nano_ids.unwrap_or_default()).await?;
            server.nanos().sync(&nano_ids).await?;
            audit::by(user, Did::AppConnected)
                .about(About::Connection, server.id)
                .save()
                .await?;

            Ok(server)
        })
        .await?;

    record(&server, opened).await?;

    Ok(server)
}

/// Use a new secret for a server, and start over with whether it works. Returns the server as it
/// was, unless it's gone.
pub async fn replace_secret(server: &McpServer, login: &Login, secret: &str) -> laravel::Result<Option<McpServer>> {
    replace_way_in(server, login, None, secret).await
}

/// The same, for one that's at another address from now on.
pub async fn replace_way_in(
    server: &McpServer,
    login: &Login,
    address: Option<&str>,
    secret: &str,
) -> laravel::Result<Option<McpServer>> {
    let secret = laravel::crypt::encrypt_string(secret)?;

    let before = login
        .transaction(async || {
            let before = McpServer::find(server.id).await?;
            McpServer::query()
                .filter(McpServer::id.eq(server.id))
                .update()
                .address(address.unwrap_or(&server.address))
                .encrypted_secret(Some(secret.clone()))
                .version(new_version())
                .needs_sign_in(false)
                .problem(None::<String>)
                .expires_at(None::<Timestamp>)
                .expires_typed(false)
                .told_soon(false)
                .key_failures(0_u32)
                .failing_since(None::<Timestamp>)
                .await?;

            Ok(before)
        })
        .await?;

    // An open chat may be asking for it...
    tell(server).await?;

    Ok(before)
}

/// Take a server's sign-in away, and say why. Its caller saves this together with the reason for it.
pub async fn sign_out(server: &McpServer, why: &str) -> laravel::Result<()> {
    McpServer::query()
        .filter(McpServer::id.eq(server.id))
        .update()
        .encrypted_secret(None::<String>)
        // A check that's under way says nothing about this...
        .version(new_version())
        .needs_sign_in(true)
        .problem(Some(why.to_owned()))
        .await?;

    Ok(())
}

fn new_version() -> String {
    laravel::str::uuid7().to_string()
}

/// Connect to a saved server, renewing its sign-in if it has to. `rejected` is a token it turned down.
async fn open(server: &McpServer, rejected: Option<&str>) -> laravel::Result<Result<Session, Failure>> {
    let address = match read_address(server.user_id, &server.address).await? {
        Ok(address) => address,
        Err(reason) => return Ok(Err(Failure::Address(reason))),
    };
    let credential = match sign_ins::credential(server, &address, rejected).await? {
        Ok(credential) => credential,
        Err(failure) => return Ok(Err(failure)),
    };
    let opened = connect(server.user_id, &address, &credential).await?;

    if server.sign_in == SignIn::Managed {
        return Ok(match opened {
            // It lists the tools whether they work or not...
            Ok(_) if managed_apps::has_ended(server).await? => Err(Failure::NeedsSignIn),
            Err(Failure::Status(404)) => Err(Failure::NeedsSignIn),
            opened => opened,
        });
    }

    // It may have ended early, or on another clock...
    if let (Err(Failure::NeedsSignIn), None, SignIn::Oauth, Credential::Bearer(rejected)) =
        (&opened, rejected, server.sign_in, &credential)
    {
        return Ok(match sign_ins::credential(server, &address, Some(rejected)).await? {
            Ok(credential) => connect(server.user_id, &address, &credential).await?,
            Err(failure) => Err(failure),
        });
    }

    Ok(opened)
}

/// Connect to a server and remember what came of it.
pub async fn check(server: &McpServer) -> laravel::Result<Result<Session, Failure>> {
    check_without(server, None).await
}

/// The same as [`check`], but not with the token the server just turned down.
pub async fn check_without(server: &McpServer, rejected: Option<&str>) -> laravel::Result<Result<Session, Failure>> {
    // There's nowhere to read this one again...
    if server.is_pasted() {
        return apis::as_saved(server).await;
    }

    if let Some(place) = &server.description_address {
        return apis::check(server, place).await;
    }

    let opened = open(server, rejected).await?;
    record(server, opened.as_ref().map_err(Clone::clone)).await?;

    Ok(opened)
}

/// Read the descriptions of these APIs again, for what changed in them. One that has to wait too long
/// for others is as good as it was, and gets its turn another time.
pub async fn read_again(apis: Vec<McpServer>) -> laravel::Result<()> {
    for api in apis {
        // What's wrong with one says nothing about the next...
        if let Err(error) = apis::check_if_old(&api).await {
            laravel::report(error);
        }
    }

    Ok(())
}

/// Whether to ask again what a server offers, now that a run starts.
pub fn is_old(server: &McpServer) -> bool {
    let now = laravel::now().timestamp().as_second();

    !server.needs_sign_in && !server.is_pasted() && server.checked_at.is_none_or(|at| now - at.as_second() > MAX_AGE)
}

/// Remember whether a server works, and which tools it has.
pub async fn record(server: &McpServer, opened: Result<&Session, Failure>) -> laravel::Result<()> {
    let failure = opened.as_ref().err();
    let shown = db::transaction(async |_tx| {
        // A sign-in that was replaced meanwhile says nothing about the new one...
        let current = McpServer::query()
            .filter(McpServer::id.eq(server.id))
            .filter(McpServer::version.eq(&server.version))
            .first()
            .await?;
        let Some(mut current) = current else {
            return Ok(None);
        };
        let before = (current.needs_sign_in, current.problem.clone());
        // Reading what an API says about itself takes no key...
        let says_nothing = failure.map_or(server.kind == ServerKind::Api, |failure| !failure.says_about_sign_in());
        let after = match failure {
            // Another check may have found that out while this one only heard nothing...
            _ if before.0 && (says_nothing || matches!(failure, Some(Failure::NeedsMore(_)))) => before.clone(),
            _ => (
                failure == Some(&Failure::NeedsSignIn),
                failure.map(|failure| failure.explain(&server.name)),
            ),
        };

        update!(current {
            needs_sign_in: after.0,
            problem: after.1.clone(),
            checked_at: Some(laravel::now().timestamp()),
        })
        .await?;

        // Someone tried one that was off, and it works...
        if before.0 && !after.0 {
            update!(current {
                key_failures: 0_u32,
                failing_since: None::<Timestamp>,
            })
            .await?;
        }

        if after.0 && !before.0 {
            Box::pin(expiries::sign_in_ended(&current)).await?;
        }

        Ok(Some(before != after))
    })
    .await?;

    if shown == Some(true) {
        tell(server).await?;
    }

    if let Some(Failure::NeedsMore(Some(scope))) = failure {
        ask_for_more(server.id, scope).await?;
    }

    match opened {
        Ok(session) if shown.is_some() => keep_tools(server.id, &session.tools).await,
        _ => Ok(()),
    }
}

/// Remember what a sign-in has to allow, next to what the server wanted before.
async fn ask_for_more(server_id: u64, scope: &str) -> laravel::Result<()> {
    db::transaction(async |_tx| {
        let Some(mut server) = McpServer::find(server_id).await? else {
            return Ok(());
        };
        let joined = sign_ins::join_scopes(server.scope.as_deref(), scope);

        // One that asks for something new each time shouldn't fill the address of the sign-in page...
        if joined.len() > MAX_SCOPE_BYTES {
            return Ok(());
        }

        update!(server { scope: Some(joined) }).await
    })
    .await
}

/// Save the tools a server has now. New ones and ones that changed ask first, until their owner
/// has looked at them.
async fn keep_tools(server_id: u64, offered: &[Offered]) -> laravel::Result<()> {
    let changed_for = db::transaction(async |_tx| {
        let Some(server) = McpServer::find(server_id).await? else {
            return Ok(None);
        };
        let known = McpTool::query()
            .filter(McpTool::mcp_server_id.eq(server_id))
            .get()
            .await?;
        let is_the_same = |known: &McpTool| {
            let tool = offered.iter().find(|tool| tool.name == known.name);
            known.offered == tool.is_some()
                && tool.is_none_or(|tool| {
                    known.fingerprint == tool.fingerprint && known.problem.as_deref() == tool.problem
                })
        };
        let is_known = |tool: &Offered| known.iter().any(|known| known.name == tool.name);
        let changed = !known.iter().all(is_the_same) || !offered.iter().all(is_known);

        for tool in offered {
            let problem = tool.problem.map(str::to_owned);

            match known.iter().find(|known| known.name == tool.name) {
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
                        .operation(tool.operation.clone().map(Json))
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
                        operation: tool.operation.clone().map(Json),
                        rule: ToolRule::Default,
                        offered: true,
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

        Ok(changed.then(|| Person::from(&server)))
    })
    .await?;

    match changed_for {
        Some(person) => tell(person).await,
        None => Ok(()),
    }
}

/// Have a person's open pages read their connections again. A chat may be asking about one.
pub async fn tell(person: impl Into<Person>) -> laravel::Result<()> {
    laravel::resolve::<Feed>().await?.person_changed(person);

    Ok(())
}

/// Returns false, and changes nothing, if another one of theirs has the name.
pub async fn rename(server: &McpServer, name: &str) -> laravel::Result<bool> {
    let renamed = db::transaction(async |_tx| {
        if connection_names::is_taken(server.into(), name, Some(server.id)).await? {
            return Ok(false);
        }

        McpServer::query()
            .filter(McpServer::id.eq(server.id))
            .update()
            .name(name)
            .await?;

        Ok(true)
    })
    .await?;

    if renamed {
        tell(server).await?;
    }

    Ok(renamed)
}

/// Choose which nanos may use a server.
pub async fn share(server: &McpServer, login: &Login, all_nanos: bool, nano_ids: &[u64]) -> laravel::Result<()> {
    let nano_ids = own_nanos(server, nano_ids).await?;

    login
        .transaction(async || {
            McpServer::query()
                .filter(McpServer::id.eq(server.id))
                .update()
                .all_nanos(all_nanos)
                .await?;
            server.nanos().sync(&nano_ids).await
        })
        .await?;

    tell(server).await
}

/// Choose whether a server's token also signs in `git` and `gh` on the computers of its nanos.
pub async fn use_on_computers(server: &McpServer, login: &Login, on_computers: bool) -> laravel::Result<()> {
    login
        .transaction(async || {
            McpServer::query()
                .filter(McpServer::id.eq(server.id))
                .update()
                .on_computers(on_computers)
                .await
        })
        .await?;

    tell(server).await
}

/// Leave out the nanos that aren't theirs, or are gone.
async fn own_nanos(person: impl Into<Person>, nano_ids: &[u64]) -> laravel::Result<Vec<u64>> {
    let nanos = spaces::nanos_of(person).await?;

    Ok(nanos
        .into_iter()
        .map(|nano| nano.id)
        .filter(|id| nano_ids.contains(id))
        .collect())
}

/// Whether a nano may use a server while it works for this person. Nobody's run ever gets to use
/// someone else's.
pub async fn may_use(nano: &Nano, person: impl Into<Person>, server: &McpServer) -> laravel::Result<bool> {
    if Person::from(server) != person.into() {
        return Ok(false);
    }

    Ok(server.all_nanos || server.nanos().query().filter(Nano::id.eq(nano.id)).exists().await?)
}

/// Always allow a tool that its owner has seen as it is now. A block stays.
pub async fn always_allow(server_id: u64, tool_id: u64, fingerprint: &str) -> laravel::Result<()> {
    McpTool::query()
        .filter(McpTool::id.eq(tool_id))
        .filter(McpTool::mcp_server_id.eq(server_id))
        .filter(McpTool::fingerprint.eq(fingerprint))
        .filter(McpTool::approved_fingerprint.eq(fingerprint))
        .filter(McpTool::rule.ne(ToolRule::Block))
        .update()
        .rule(ToolRule::Allow)
        .await?;

    Ok(())
}

/// Set the rule for tools as their owner saw them, or only note that they were seen.
///
/// Returns false, and changes nothing, if one of them has changed since.
pub async fn review(
    server: &McpServer,
    login: &Login,
    seen: &[(u64, String)],
    rule: Option<ToolRule>,
) -> laravel::Result<bool> {
    let saved = login
        .transaction(async || {
            // Compared in here, because a check may store a new version at any time...
            let tools = McpTool::query()
                .filter(McpTool::mcp_server_id.eq(server.id))
                .filter(McpTool::offered.eq(true))
                .lock_for_update()
                .get()
                .await?;
            let still_the_same = seen.iter().all(|(id, fingerprint)| {
                tools
                    .iter()
                    .any(|tool| tool.id == *id && tool.fingerprint == *fingerprint)
            });

            if !still_the_same {
                return Ok(false);
            }

            for (id, fingerprint) in seen {
                let tool = McpTool::query()
                    .filter(McpTool::id.eq(*id))
                    .filter(McpTool::fingerprint.eq(fingerprint));
                let tool = tool.update().approved_fingerprint(Some(fingerprint.clone()));

                match rule {
                    Some(rule) => tool.rule(rule).await?,
                    None => tool.await?,
                };

                unread_tools::forget(*id, fingerprint).await?;
            }

            Ok(true)
        })
        .await?;

    if saved {
        tell(server).await?;
    }

    Ok(saved)
}
