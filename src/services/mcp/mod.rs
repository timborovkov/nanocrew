//! Talks to MCP servers over Streamable HTTP. Everything a server says is untrusted: it's limited
//! in size and time, and never logged.

pub mod forms;
pub mod gmail;
pub mod json_schema;
mod meter;
pub mod oauth;
mod results;
pub mod schemas;
mod sent_files;

use std::error::Error;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Bytes;
use laravel::http::client::reqwest;
use laravel::http::client::reqwest::header::{AUTHORIZATION, HeaderName, HeaderValue};
use rmcp::model::{
    CallToolRequest, CallToolRequestParams, CallToolResponse, CallToolResult, ClientConfig, ClientRequest,
    ElicitationCapability, FormElicitationCapability, Implementation, JsonObject, ProtocolVersion, RequestMetaObject,
    ServerResult,
};
use rmcp::service::{
    ClientInitializeError, ClientLifecycleMode, ClientServiceExt, PeerRequestOptions, RunningService, ServiceError,
};
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::transport::streamable_http_client::{
    AuthRequiredError, HttpStatusError, InsufficientScopeError, StreamableHttpClientTransportConfig,
    StreamableHttpError,
};
use rmcp::{RoleClient, model::ClientCapabilities};

use crate::services::addresses::{Address, NEEDS_HTTPS, NOT_YOURS};
use crate::services::api::Api;
use crate::services::apps::{self, KeyCheck};
use forms::{Inquiry, Reply, Unasked};
use gmail::Attachments;
use meter::{Meter, MeteredClient};
use results::Results;
pub use results::cut;
use schemas::Offered;
pub use sent_files::{SentFile, Unsent, name_given};

/// Long enough for a server that has to wake up first, and for an older one that ignores the
/// first question it's asked.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(25);
const CALL_TIMEOUT: Duration = Duration::from_secs(180);
/// How often a server may want a call again without asking anything.
const MAX_ROUNDS: usize = 4;
const BETWEEN_ROUNDS: Duration = Duration::from_secs(1);
/// Files come inside the answer, a third larger than they are, and some servers send all of it twice.
const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;
/// Google Drive's tool that returns a file.
const DOWNLOAD: &str = "download_file_content";
/// Enough for a tool's whole answer when it comes with an error status.
const MAX_ERROR_BYTES: usize = 16 * 1024;
const MAX_PAGES: usize = 20;
pub const MAX_TOOLS: usize = 200;

/// Headers the connection needs for itself.
const RESERVED_HEADERS: [&str; 12] = [
    "accept",
    "accept-encoding",
    "connection",
    "content-encoding",
    "content-length",
    "content-type",
    "expect",
    "host",
    "last-event-id",
    "te",
    "transfer-encoding",
    "upgrade",
];

/// What proves who we are to one server.
#[derive(Clone)]
pub enum Credential {
    None,
    Bearer(String),
    Header(String, String),
}

/// Why a server couldn't be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    Address(&'static str),
    NeedsSignIn,
    /// The sign-in works, but doesn't allow this. Holds what would.
    NeedsMore(Option<String>),
    Unreachable,
    TimedOut,
    /// The answer stopped halfway, or was more than fits.
    BrokeOff,
    Redirects,
    TooLarge,
    NotMcp,
    /// What an API says about itself can't be used, and why.
    Description(&'static str),
    /// Nothing was asked, because there's too much going on here.
    Busy(&'static str),
    Status(u16),
    /// The server answered, and turned this down in its own words.
    Refused(String),
}

/// How services say that a key is no good, where the server lets everyone in and only finds out later. Plain words
/// like "unauthorized" can be about a page that a tool looked up.
const NO_GOOD: [&str; 16] = [
    "invalid api key",
    "invalid_api_key",
    "incorrect api key",
    "api key is invalid",
    "api key expired",
    "api key has expired",
    "invalid token",
    "invalid_token",
    "invalid access token",
    "invalid authentication",
    "invalid_auth",
    "token expired",
    "token_expired",
    "token has expired",
    "token is expired",
    "bad credentials",
];

/// Longer than this, it's content and not an error.
const MAX_BLAME_BYTES: usize = 1_000;

/// Whether what a tool failed with is about the key. It's a stranger's text, so it only ever counts as one failure of
/// many.
pub fn blames_the_key(text: &str) -> bool {
    if text.len() > MAX_BLAME_BYTES {
        return false;
    }

    let text = text.to_ascii_lowercase();

    // An API's own status comes first...
    NO_GOOD.iter().any(|known| text.contains(known)) || text.starts_with("status 403\n") && !text.contains("rate limit")
}

/// An open connection to a server, closed when it's dropped, or an API that's ready to use.
pub struct Session {
    way: Way,
    /// The token it was opened with, to say which one was turned down.
    token: Option<String>,
    key_check: Option<KeyCheck>,
    pub tools: Vec<Offered>,
    /// What's behind the tool that Gmail's own server lacks.
    attachments: Option<Attachments>,
    is_drive: bool,
}

enum Way {
    Mcp(Box<RunningService<RoleClient, ClientConfig>>, Meter),
    Api(Api),
}

/// What a tool sent back, for the model to read.
#[derive(Debug, PartialEq, Eq)]
pub struct Returned {
    pub text: String,
    pub files: Vec<SentFile>,
    pub failed: bool,
}

/// What came of a call.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    Returned(Returned),
    /// The server did nothing yet, and first wants to know this.
    Asks(Inquiry),
    /// The same, but nobody can be asked that.
    Unasked(Unasked),
}

impl Session {
    pub async fn open(address: &Address, credential: &Credential) -> Result<Self, Failure> {
        let meter = Meter::new();
        let opened = tokio::select! {
            biased;
            () = meter.overflowed() => Err(Failure::TooLarge),
            opened = Self::handshake(address, credential, meter.clone()) => opened,
            () = tokio::time::sleep(CONNECT_TIMEOUT) => Err(Failure::TimedOut),
        };

        match opened {
            // The protocol's own library leaves out that it wasn't allowed to connect...
            Err(Failure::Unreachable) => Err(address.refusal().await.map_or(Failure::Unreachable, Failure::Address)),
            opened => opened,
        }
    }

    async fn handshake(address: &Address, credential: &Credential, meter: Meter) -> Result<Self, Failure> {
        let client = address.transport().map_err(|_| Failure::Unreachable)?;
        let client = MeteredClient::new(client, meter.clone());
        let mut config = StreamableHttpClientTransportConfig::with_uri(address.url.as_str())
            .max_json_response_size(MAX_RESPONSE_BYTES)
            .max_sse_event_size(MAX_RESPONSE_BYTES)
            .max_error_response_size(MAX_ERROR_BYTES);

        if let Some((name, value)) = credential.header()? {
            config = config.custom_headers([(name, value)].into());
        }

        let me = ClientConfig::new(
            ClientCapabilities::default(),
            Implementation::new("nanocrew", env!("CARGO_PKG_VERSION")),
        );
        let running = me
            .serve_with_lifecycle(
                StreamableHttpClientTransport::with_client(client, config),
                ClientLifecycleMode::Auto {
                    preferred_versions: vec![ProtocolVersion::LATEST],
                    legacy_version: Some(ProtocolVersion::LATEST_WITH_INITIALIZE),
                },
            )
            .await
            .map_err(|error| read_opening(&error))?;

        let listed = running
            .list_all_tools_with_max_pages(MAX_PAGES)
            .await
            .map_err(|error| read_error(&error))?;

        Ok(Self {
            way: Way::Mcp(Box::new(running), meter),
            token: match credential {
                Credential::Bearer(token) => Some(token.clone()),
                _ => None,
            },
            key_check: None,
            tools: schemas::read(listed.items),
            attachments: None,
            is_drive: apps::at(&address.url).is_some_and(|app| app.id == "google-drive"),
        })
    }

    /// An API, with the tools its description makes. Nothing is sent before one is used.
    pub fn of_api(api: Api, tools: Vec<Offered>) -> Self {
        Self {
            token: api.token().map(str::to_owned),
            way: Way::Api(api),
            key_check: None,
            tools,
            attachments: None,
            is_drive: false,
        }
    }

    /// Offer Gmail's attachments too, next to its server's own tools. Nothing changes if that has such a tool by now.
    pub fn with_attachments(mut self, attachments: Attachments) -> Self {
        let tool = gmail::tool();

        if self.tools.iter().all(|offered| offered.name != tool.name) {
            self.tools.push(tool);
            self.attachments = Some(attachments);
        }

        self
    }

    pub fn token(&self) -> Option<&str> {
        self.token.as_deref()
    }

    /// Close it again if the check says the key is wrong, or isn't for this service. Whatever else goes wrong
    /// says nothing about that.
    pub async fn with_key_checked(mut self, check: KeyCheck) -> Result<Self, Failure> {
        self.key_check = Some(check);

        match tokio::time::timeout(CONNECT_TIMEOUT, self.call(check.tool, JsonObject::new(), None)).await {
            Ok(Err(Failure::NeedsSignIn)) => Err(Failure::NeedsSignIn),
            Ok(Err(failure @ Failure::NeedsMore(_))) if check.speaks_for_all => Err(failure),
            Ok(Ok(Outcome::Returned(returned))) if turns_key_down(&returned.text) => Err(Failure::NeedsSignIn),
            _ => Ok(self),
        }
    }

    /// Use a tool. The `reply` is what someone answered to what the server asked about exactly this call.
    pub async fn call(&self, tool: &str, arguments: JsonObject, reply: Option<&Reply>) -> Result<Outcome, Failure> {
        if let Some(attachments) = self.attachments.as_ref().filter(|_| tool == gmail::TOOL) {
            return attachments.get(&arguments).await.map(Outcome::Returned);
        }

        let (running, meter) = match &self.way {
            Way::Mcp(running, meter) => (running, meter),
            Way::Api(api) => {
                return self.call_api(api, tool, &arguments, None).await;
            }
        };
        let mut request = CallToolRequestParams::new(tool.to_owned()).with_arguments(arguments);

        if let Some(reply) = reply {
            request.request_state.clone_from(&reply.state);
            request.input_responses = Some(reply.answers.clone());
        }

        // A server may only want the call again, to go on with it...
        for _ in 0..MAX_ROUNDS {
            meter.reset();

            let answer = tokio::select! {
                biased;
                () = meter.overflowed() => return Err(Failure::TooLarge),
                answer = ask(running, request.clone()) => {
                    answer.map_err(|error| self.read_refusal(read_error(&error)))?
                }
                () = tokio::time::sleep(CALL_TIMEOUT) => return Err(Failure::TimedOut),
            };

            let asked = match answer {
                CallToolResponse::Complete(result) => {
                    return Ok(Outcome::Returned(Results::read(
                        result,
                        self.is_drive && tool == DOWNLOAD,
                    )));
                }
                CallToolResponse::InputRequired(asked) => asked,
                _ => {
                    return Ok(Outcome::Returned(Returned {
                        text: "The server wants to finish this later, and Nanocrew can't wait for that yet. It may \
                               still do it."
                            .to_owned(),
                        files: Vec::new(),
                        failed: true,
                    }));
                }
            };

            if asked
                .input_requests
                .as_ref()
                .is_some_and(|requests| !requests.is_empty())
            {
                return Ok(Inquiry::read(asked).map_or_else(Outcome::Unasked, Outcome::Asks));
            }

            request.request_state = asked.request_state;
            request.input_responses = None;
            tokio::time::sleep(BETWEEN_ROUNDS).await;
        }

        Ok(Outcome::Unasked(Unasked::Unknown))
    }

    /// Use a tool of an API that sends a file.
    pub async fn send_file(&self, tool: &str, arguments: &JsonObject, file: Bytes) -> Result<Outcome, Failure> {
        match &self.way {
            Way::Api(api) => self.call_api(api, tool, arguments, Some(file)).await,
            Way::Mcp(..) => Err(Failure::NotMcp),
        }
    }

    async fn call_api(
        &self,
        api: &Api,
        tool: &str,
        arguments: &JsonObject,
        file: Option<Bytes>,
    ) -> Result<Outcome, Failure> {
        let offered = self.tools.iter().find(|offered| offered.name == tool);
        let operation = offered.and_then(|offered| offered.operation.as_ref());
        let returned = api.call(operation.ok_or(Failure::NotMcp)?, arguments, file).await?;

        Ok(Outcome::Returned(returned))
    }

    /// Some turn a key down like any input that doesn't fit, so only their words tell.
    fn read_refusal(&self, failure: Failure) -> Failure {
        let refusals = self.key_check.map_or(&[][..], |check| check.refusals);

        match failure {
            Failure::Refused(text) if refusals.iter().any(|start| text.starts_with(start)) => Failure::NeedsSignIn,
            failure => failure,
        }
    }
}

/// Make one call, and say that a server may ask something first. Only a server that keeps nothing open while
/// someone thinks about it hears that. An older one would ask in the middle of the call, and its question
/// couldn't outlast a restart.
async fn ask(
    running: &RunningService<RoleClient, ClientConfig>,
    request: CallToolRequestParams,
) -> Result<CallToolResponse, ServiceError> {
    let keeps_open = running
        .peer_info()
        .is_none_or(|server| server.protocol_version.has_initialize());

    if keeps_open {
        return running.call_tool_once(request).await;
    }

    let mut can = ClientCapabilities::default();
    can.elicitation = Some(ElicitationCapability::new().with_form(FormElicitationCapability::new()));
    let mut meta = RequestMetaObject::new();
    meta.set_client_capabilities(can);

    let sent = running
        .send_cancellable_request(
            ClientRequest::CallToolRequest(CallToolRequest::new(request)),
            PeerRequestOptions::no_options().with_meta(meta),
        )
        .await?;

    match sent.await_response().await? {
        ServerResult::CallToolResult(result) => Ok(CallToolResponse::Complete(result)),
        ServerResult::InputRequiredResult(asked) => Ok(CallToolResponse::InputRequired(asked)),
        ServerResult::CreateTaskResult(task) => Ok(CallToolResponse::Task(task)),
        // One without any content is read as one of these...
        ServerResult::EmptyResult(_) | ServerResult::TaskAckResult(_) => {
            Ok(CallToolResponse::Complete(CallToolResult::default()))
        }
        _ => Err(ServiceError::UnexpectedResponse),
    }
}

impl Credential {
    pub fn header(&self) -> Result<Option<(HeaderName, HeaderValue)>, Failure> {
        let (name, value) = match self {
            Self::None => return Ok(None),
            Self::Bearer(token) => (AUTHORIZATION, format!("Bearer {token}")),
            Self::Header(name, value) => (read_header_name(name).ok_or(Failure::NeedsSignIn)?, value.clone()),
        };
        let mut value = HeaderValue::from_str(&value).map_err(|_| Failure::NeedsSignIn)?;
        value.set_sensitive(true);

        Ok(Some((name, value)))
    }
}

pub fn read_header_name(name: &str) -> Option<HeaderName> {
    let name: HeaderName = name.trim().parse().ok()?;
    let taken = RESERVED_HEADERS.contains(&name.as_str()) || name.as_str().starts_with("mcp-");

    (!taken).then_some(name)
}

impl Failure {
    /// The same as [`Self::explain`], for a server that has no name yet.
    pub fn explain_unnamed(&self) -> String {
        let text = self.explain("this server");

        match text.strip_prefix("this") {
            Some(rest) => format!("This{rest}"),
            None => text,
        }
    }

    /// Whether the server got as far as looking at the sign-in.
    pub fn says_about_sign_in(&self) -> bool {
        matches!(self, Self::NeedsSignIn | Self::NeedsMore(_))
    }

    /// Say what went wrong, to the owner or to the nano. `name` is what the owner calls the server.
    pub fn explain(&self, name: &str) -> String {
        match self {
            Self::Address(reason) | Self::Description(reason) | Self::Busy(reason) => (*reason).to_owned(),
            Self::NeedsSignIn => format!("{name} needs you to sign in again."),
            Self::NeedsMore(_) => format!(
                "{name} doesn't allow this with the current sign-in. Sign in again, or use a token that may do more."
            ),
            Self::Unreachable => format!("Nanocrew couldn't reach {name}. It may be down."),
            Self::TimedOut => format!("{name} took too long to answer."),
            Self::BrokeOff => format!("{name} broke off its answer, or sent back more than Nanocrew accepts."),
            Self::Redirects => format!("{name} redirects somewhere else. Use the address it ends up at."),
            Self::TooLarge => format!("{name} sent back more than Nanocrew accepts."),
            Self::NotMcp => format!("{name} doesn't answer like an MCP server. Check the address."),
            Self::Status(429) => format!("{name} is getting too many requests. Try again in a minute."),
            Self::Status(404) => format!("There's no MCP server at the address of {name}."),
            Self::Status(status) => {
                format!("{name} isn't working properly right now. It answered with error {status}.")
            }
            Self::Refused(_) => format!("{name} turned the request down."),
        }
    }
}

fn read_opening(error: &ClientInitializeError) -> Failure {
    match error {
        // The older way of connecting is tried last, so its answer is the one that counts...
        ClientInitializeError::LegacyFallbackFailed { discover, fallback } => match read_opening(fallback) {
            Failure::NotMcp | Failure::Unreachable => read_opening(discover),
            failure => failure,
        },
        ClientInitializeError::TransportError { error, .. } => read_chain(error.error.as_ref()),
        ClientInitializeError::ConnectionClosed(_) => Failure::Unreachable,
        ClientInitializeError::JsonRpcError(error) => Failure::Refused(shorten(&error.message)),
        _ => Failure::NotMcp,
    }
}

fn read_error(error: &ServiceError) -> Failure {
    match error {
        ServiceError::McpError(error) => Failure::Refused(shorten(&error.message)),
        ServiceError::TransportSend(error) => read_chain(error.error.as_ref()),
        ServiceError::Timeout { .. } => Failure::TimedOut,
        ServiceError::TransportClosed | ServiceError::Cancelled { .. } => Failure::BrokeOff,
        ServiceError::ListPaginationExceeded { .. } => Failure::TooLarge,
        _ => Failure::NotMcp,
    }
}

/// Find what went wrong among an error's causes.
fn read_chain(error: &(dyn Error + 'static)) -> Failure {
    let mut cause = Some(error);

    while let Some(error) = cause {
        if error.is::<AuthRequiredError>() {
            return Failure::NeedsSignIn;
        }

        if let Some(error) = error.downcast_ref::<InsufficientScopeError>() {
            return Failure::NeedsMore(error.required_scope.clone());
        }

        if let Some(error) = error.downcast_ref::<HttpStatusError>() {
            return read_status(error.status);
        }

        if let Some(error) = error.downcast_ref::<StreamableHttpError<reqwest::Error>>() {
            match error {
                StreamableHttpError::ResponseBodyTooLarge { .. } => return Failure::TooLarge,
                StreamableHttpError::UnexpectedContentType(_) | StreamableHttpError::Deserialize(_) => {
                    return Failure::NotMcp;
                }
                StreamableHttpError::HttpStatus(error) => return read_status(error.status),
                StreamableHttpError::UnexpectedServerResponse(text) => return read_unexpected(text),
                StreamableHttpError::Sse(_) if error.to_string().contains("exceed") => return Failure::TooLarge,
                _ => {}
            }
        }

        if let Some(error) = error.downcast_ref::<reqwest::Error>()
            && let Some(status) = error.status()
        {
            return read_status(status.as_u16());
        }

        let text = error.to_string();

        if let Some(reason) = [NOT_YOURS, NEEDS_HTTPS].into_iter().find(|known| text == *known) {
            return Failure::Address(reason);
        }

        cause = error.source();
    }

    Failure::Unreachable
}

/// Whether a tool's answer is that it doesn't know the key, in the way Sentry, Firecrawl or Treg says it.
fn turns_key_down(text: &str) -> bool {
    let says_so = ["**Access Token Rejected**", "The Firecrawl API key is invalid"];

    if says_so.iter().any(|start| text.starts_with(start)) {
        return true;
    }

    serde_json::from_str::<serde_json::Value>(text).is_ok_and(|answer| {
        answer["error"]
            .as_str()
            .is_some_and(|error| error.starts_with("not signed in"))
    })
}

/// A status without a challenge comes back as text that starts with it, such as `HTTP 401`, and ends with
/// what the server sent.
fn read_unexpected(text: &str) -> Failure {
    let status = text
        .split(|c: char| !c.is_ascii_digit())
        .find(|part| part.len() == 3)
        .and_then(|status| status.parse().ok());

    match status {
        Some(status) if text.starts_with("HTTP ") => match read_status(status) {
            failure if failure.says_about_sign_in() => failure,
            failure if (400..500).contains(&status) => read_reason(text).map_or(failure, Failure::Refused),
            failure => failure,
        },
        _ => Failure::NotMcp,
    }
}

/// Why a tool turned a call down, if its answer came with an error status, as Google's do.
fn read_reason(text: &str) -> Option<String> {
    let (_, body) = text.split_once(": ")?;
    let mut answer: serde_json::Value = serde_json::from_str(body).ok()?;
    let result: CallToolResult = serde_json::from_value(answer.get_mut("result")?.take()).ok()?;
    let returned = Results::read(result, false);

    (returned.failed && !returned.text.trim().is_empty()).then(|| shorten(&returned.text))
}

fn read_status(status: u16) -> Failure {
    match status {
        300..=399 => Failure::Redirects,
        401 => Failure::NeedsSignIn,
        403 => Failure::NeedsMore(None),
        405 | 406 | 415 => Failure::NotMcp,
        _ => Failure::Status(status),
    }
}

fn shorten(text: &str) -> String {
    text.chars().take(1000).collect()
}

/// Sessions are shared by calls that a nano makes at the same time.
pub type SharedSession = Arc<Session>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_without_a_tools_answer_goes_by_its_status() {
        for body in [
            "",
            "[]",
            "\"no\"",
            "null",
            "{}",
            r#"{ "result": [] }"#,
            r#"{ "result": { "content": [] } }"#,
        ] {
            let text = format!("HTTP 400 Bad Request: {body}");

            assert_eq!(read_unexpected(&text), Failure::Status(400), "{body}");
        }
    }
}
