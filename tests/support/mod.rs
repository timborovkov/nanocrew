//! A fake MCP server on this machine, with its own sign-in. It can behave as badly as real ones.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// What the server does. Tests change it while it runs.
pub struct Behaviour {
    pub tools: Vec<Value>,
    /// The token it wants, if it wants one.
    pub token: Option<String>,
    /// The token it wants for calling a tool, if that's another one.
    pub call_token: Option<String>,
    /// Another header it wants instead.
    pub header: Option<(String, String)>,
    /// Whether it speaks the newest version, without a handshake.
    pub modern: bool,
    pub call: Call,
    /// Answers for any path, before anything else is looked at.
    pub instead: Vec<(String, String)>,
    pub issuer: Option<String>,
    pub registers: bool,
    /// Whether it says it takes new apps, and then doesn't.
    pub refuses_apps: bool,
    /// Whether an app may be the address of a document about it.
    pub reads_documents: bool,
    pub pkce: bool,
    pub names_itself: bool,
    /// What the token address answers with, one at a time.
    pub grants: VecDeque<(u16, Value)>,
    pub token_delay: Duration,
}

pub enum Call {
    Says(String),
    #[allow(dead_code, reason = "not every test file needs it")]
    /// Asks these fields in a form before it does anything, and says no to "DENY_ONCE".
    Asks(Value),
    #[allow(dead_code, reason = "not every test file needs it")]
    /// Asks the same, but no longer takes an answer to it.
    Forgets(Value),
    #[allow(dead_code, reason = "not every test file needs it")]
    /// Asks the same, and once more instead of taking the first answer, as Google does with one that's too late.
    Renews(Value),
    /// Answers with these blocks of content.
    Sends(Value),
    /// Starts a stream that never ends or says anything useful.
    Endless,
    /// Sends one event that never ends.
    Flood,
    /// Sends event after event as fast as it can.
    Chatter,
    /// Asks something with each event, and never listens to the answers.
    Pings,
    /// Wants a sign-in that allows this.
    Scope(String),
    Never,
    Status(u16),
    /// Turns the call down in words, with a status that says so too.
    Refuses(u16, String),
}

#[derive(Clone, Debug)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub head: String,
    pub body: String,
    /// Whether the client left before it had the whole answer.
    pub left: bool,
}

#[derive(Clone)]
pub struct FakeServer {
    pub origin: String,
    behaviour: Arc<Mutex<Behaviour>>,
    seen: Arc<Mutex<Vec<Request>>>,
}

pub fn tool(name: &str, description: &str) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": {
            "type": "object",
            "properties": { "query": { "type": "string", "description": "What to look for." } },
            "required": ["query"],
        },
        "annotations": { "readOnlyHint": true },
    })
}

impl FakeServer {
    pub async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("a free port");
        let server = Self {
            origin: format!("http://{}", listener.local_addr().expect("an address")),
            behaviour: Arc::new(Mutex::new(Behaviour {
                tools: vec![tool("search", "Search the notes.")],
                token: None,
                call_token: None,
                header: None,
                modern: true,
                call: Call::Says("Buy milk".to_owned()),
                instead: Vec::new(),
                issuer: None,
                registers: true,
                refuses_apps: false,
                reads_documents: false,
                pkce: true,
                names_itself: true,
                grants: VecDeque::new(),
                token_delay: Duration::ZERO,
            })),
            seen: Arc::default(),
        };
        let accepting = server.clone();

        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let server = accepting.clone();
                tokio::spawn(async move { server.answer(socket).await });
            }
        });

        server
    }

    pub fn address(&self) -> String {
        format!("{}/mcp", self.origin)
    }

    pub fn change(&self) -> MutexGuard<'_, Behaviour> {
        self.behaviour.lock().expect("the lock")
    }

    pub fn seen(&self) -> Vec<Request> {
        self.seen.lock().expect("the lock").clone()
    }

    /// The bodies of the requests for one method of the protocol, such as `tools/call`.
    pub fn calls(&self, method: &str) -> Vec<Value> {
        self.seen()
            .iter()
            .filter_map(|request| serde_json::from_str::<Value>(&request.body).ok())
            .filter(|body| body["method"] == method)
            .collect()
    }

    pub fn requests(&self, path: &str) -> Vec<Request> {
        self.seen().into_iter().filter(|request| request.path == path).collect()
    }

    async fn answer(&self, mut socket: TcpStream) {
        let Some(request) = read(&mut socket).await else {
            return;
        };
        let index = {
            let mut seen = self.seen.lock().expect("the lock");
            seen.push(request.clone());
            seen.len() - 1
        };

        if self.reply(&mut socket, &request).await.is_err() {
            self.seen.lock().expect("the lock")[index].left = true;
        }

        let _ = socket.shutdown().await;
    }

    async fn reply(&self, socket: &mut TcpStream, request: &Request) -> std::io::Result<()> {
        let instead = {
            let behaviour = self.change();
            let found = behaviour
                .instead
                .iter()
                .find(|(path, _)| *path == request.path || request.path.split('?').next() == Some(path));
            found.map(|(_, answer)| answer.clone())
        };

        if let Some(answer) = instead {
            return socket.write_all(answer.as_bytes()).await;
        }

        match (request.method.as_str(), request.path.as_str()) {
            ("POST", "/mcp") => self.mcp(socket, request).await,
            ("DELETE", "/mcp") => send(socket, 200, &json!({})).await,
            ("GET", "/.well-known/oauth-protected-resource/mcp") => {
                let issuer = self.origin.clone();
                let body = json!({ "resource": self.address(), "authorization_servers": [issuer], "scopes_supported": ["notes:read"] });
                send(socket, 200, &body).await
            }
            ("GET", "/.well-known/oauth-authorization-server") => {
                let body = self.metadata();
                send(socket, 200, &body).await
            }
            ("POST", "/register") if self.change().refuses_apps => {
                send(socket, 403, &json!({ "error": "access_denied" })).await
            }
            ("POST", "/register") => {
                send(
                    socket,
                    201,
                    &json!({ "client_id": "nanocrew-client", "token_endpoint_auth_method": "none" }),
                )
                .await
            }
            ("POST", "/token") => {
                let (grant, delay) = {
                    let mut behaviour = self.change();
                    let grant = behaviour.grants.pop_front();
                    (grant, behaviour.token_delay)
                };
                tokio::time::sleep(delay).await;
                let (status, body) = grant.unwrap_or((400, json!({ "error": "invalid_grant" })));
                send(socket, status, &body).await
            }
            ("POST", "/revoke") => send(socket, 200, &json!({})).await,
            _ => send(socket, 404, &json!({})).await,
        }
    }

    fn metadata(&self) -> Value {
        let behaviour = self.change();
        let origin = &self.origin;
        let mut body = json!({
            "issuer": behaviour.issuer.as_ref().unwrap_or(origin),
            "authorization_endpoint": format!("{origin}/authorize"),
            "token_endpoint": format!("{origin}/token"),
            "revocation_endpoint": format!("{origin}/revoke"),
            "authorization_response_iss_parameter_supported": behaviour.names_itself,
        });

        if behaviour.registers {
            body["registration_endpoint"] = json!(format!("{origin}/register"));
        }

        if behaviour.reads_documents {
            body["client_id_metadata_document_supported"] = json!(true);
        }

        if behaviour.pkce {
            body["code_challenge_methods_supported"] = json!(["S256"]);
        }

        body
    }

    async fn mcp(&self, socket: &mut TcpStream, request: &Request) -> std::io::Result<()> {
        let head = request.head.to_ascii_lowercase();
        let message: Value = serde_json::from_str(&request.body).unwrap_or_default();

        // An answer to one of its own questions...
        if message.get("method").is_none() && matches!(self.change().call, Call::Pings) {
            return hang(socket).await;
        }

        let allowed = {
            let behaviour = self.change();
            let is_call = message["method"] == "tools/call";
            let wanted = behaviour.call_token.as_ref().filter(|_| is_call);
            let token = wanted.or(behaviour.token.as_ref()).is_none_or(|token| {
                head.contains(&format!("authorization: bearer {}\r\n", token.to_ascii_lowercase()))
            });
            let header = behaviour
                .header
                .as_ref()
                .is_none_or(|(name, value)| head.contains(&format!("{name}: {value}\r\n").to_ascii_lowercase()));
            token && header
        };

        if !allowed {
            let metadata = format!("{}/.well-known/oauth-protected-resource/mcp", self.origin);
            let answer = format!(
                "HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Bearer resource_metadata=\"{metadata}\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );

            return socket.write_all(answer.as_bytes()).await;
        }

        let method = message["method"].as_str().unwrap_or_default();
        let (modern, tools) = {
            let behaviour = self.change();
            (behaviour.modern, behaviour.tools.clone())
        };
        let mut result = match method {
            "server/discover" if modern => json!({
                "supportedVersions": ["2026-07-28"],
                "capabilities": { "tools": {} },
            }),
            "initialize" if !modern => json!({
                "protocolVersion": "2025-11-25",
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "fake", "version": "1" },
            }),
            "tools/list" => json!({ "tools": tools }),
            "tools/call" => return self.call(socket, &message).await,
            _ if message.get("id").is_none() => return send(socket, 202, &Value::Null).await,
            _ => {
                let error = json!({ "code": -32601, "message": "Method not found" });
                return send(
                    socket,
                    200,
                    &json!({ "jsonrpc": "2.0", "id": message["id"], "error": error }),
                )
                .await;
            }
        };

        if modern {
            result["resultType"] = json!("complete");
            result["ttlMs"] = json!(0);
            result["cacheScope"] = json!("private");
        }

        send(
            socket,
            200,
            &json!({ "jsonrpc": "2.0", "id": message["id"], "result": result }),
        )
        .await
    }

    async fn call(&self, socket: &mut TcpStream, message: &Value) -> std::io::Result<()> {
        const STREAM: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";

        let scope = match &self.change().call {
            Call::Scope(scope) => Some(scope.clone()),
            _ => None,
        };

        if let Some(scope) = scope {
            let answer = format!(
                "HTTP/1.1 403 Forbidden\r\nWWW-Authenticate: Bearer error=\"insufficient_scope\", scope=\"{scope}\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );

            return socket.write_all(answer.as_bytes()).await;
        }

        let asked = match &self.change().call {
            Call::Asks(fields) => Some((fields.clone(), FIRST_STATE)),
            Call::Renews(fields) => Some((fields.clone(), SECOND_STATE)),
            Call::Forgets(fields) => Some((fields.clone(), "")),
            _ => None,
        };

        if let Some((fields, takes)) = asked {
            let answer = answer_to(&message["params"], &fields, takes);

            return send(
                socket,
                200,
                &merged(&json!({ "jsonrpc": "2.0", "id": message["id"] }), answer),
            )
            .await;
        }

        let refusal = match &self.change().call {
            Call::Refuses(status, text) => Some((*status, text.clone())),
            _ => None,
        };

        if let Some((status, text)) = refusal {
            let result = json!({ "isError": true, "content": [{ "type": "text", "text": text }] });
            let body = json!({ "jsonrpc": "2.0", "id": message["id"], "result": result });

            return send(socket, status, &body).await;
        }

        let content = match &self.change().call {
            Call::Says(text) => Ok(json!([{ "type": "text", "text": text }])),
            Call::Sends(content) => Ok(content.clone()),
            Call::Status(status) => Err(Some(*status)),
            Call::Endless => Err(Some(0)),
            Call::Flood => Err(Some(1)),
            Call::Chatter => Err(Some(2)),
            Call::Pings => Err(Some(3)),
            Call::Never | Call::Scope(_) | Call::Asks(_) | Call::Forgets(_) | Call::Renews(_) | Call::Refuses(..) => {
                Err(None)
            }
        };

        match content {
            Ok(content) => {
                let result = json!({ "resultType": "complete", "content": content });
                send(
                    socket,
                    200,
                    &json!({ "jsonrpc": "2.0", "id": message["id"], "result": result }),
                )
                .await
            }
            Err(Some(0)) => {
                socket.write_all(STREAM).await?;

                loop {
                    let event = json!({ "jsonrpc": "2.0", "method": "notifications/message", "params": { "level": "info", "data": "still here" } });
                    socket.write_all(format!("data: {event}\n\n").as_bytes()).await?;
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
            }
            Err(Some(1)) => {
                socket.write_all(STREAM).await?;
                socket.write_all(b"data: ").await?;

                loop {
                    socket.write_all(&[b'x'; 65_536]).await?;
                }
            }
            Err(Some(kind @ (2 | 3))) => {
                socket.write_all(STREAM).await?;

                for id in 0.. {
                    let event = if kind == 3 {
                        json!({ "jsonrpc": "2.0", "id": id, "method": "ping" })
                    } else {
                        json!({ "jsonrpc": "2.0", "method": "notifications/message", "params": { "level": "info", "data": "x".repeat(50_000) } })
                    };
                    socket.write_all(format!("data: {event}\n\n").as_bytes()).await?;
                }

                Ok(())
            }
            Err(Some(status)) => send(socket, status, &json!({ "secret": "words of the server" })).await,
            Err(None) => hang(socket).await,
        }
    }
}

/// Say nothing until the client hangs up.
async fn hang(socket: &mut TcpStream) -> std::io::Result<()> {
    let mut rest = [0; 1];
    let read = socket.read(&mut rest).await?;

    if read == 0 {
        Err(std::io::ErrorKind::ConnectionAborted.into())
    } else {
        Ok(())
    }
}

pub fn redirect(to: &str) -> String {
    format!("HTTP/1.1 307 Temporary Redirect\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
}

pub fn json_answer(body: &Value) -> String {
    let body = body.to_string();
    let length = body.len();

    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}"
    )
}

async fn send(socket: &mut TcpStream, status: u16, body: &Value) -> std::io::Result<()> {
    let body = if body.is_null() {
        String::new()
    } else {
        body.to_string()
    };
    let length = body.len();
    let answer = format!(
        "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}"
    );

    socket.write_all(answer.as_bytes()).await
}

async fn read(socket: &mut TcpStream) -> Option<Request> {
    let mut bytes = Vec::new();
    let mut buffer = [0; 8192];

    loop {
        if let Some(end) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&bytes[..end + 2]).into_owned();
            let length = head
                .lines()
                .find_map(|line| {
                    line.to_ascii_lowercase()
                        .strip_prefix("content-length:")?
                        .trim()
                        .parse()
                        .ok()
                })
                .unwrap_or(0);

            if bytes.len() >= end + 4 + length {
                let mut words = head.split_whitespace();

                return Some(Request {
                    method: words.next()?.to_owned(),
                    path: words.next()?.to_owned(),
                    body: String::from_utf8_lossy(&bytes[end + 4..]).into_owned(),
                    head,
                    left: false,
                });
            }
        }

        match socket.read(&mut buffer).await {
            Ok(0) | Err(_) => return None,
            Ok(length) => bytes.extend_from_slice(&buffer[..length]),
        }
    }
}

/// What the server wants back with an answer, for its first question and for the one after that.
const FIRST_STATE: &str = "only-the-server-reads-this";
const SECOND_STATE: &str = "only-the-server-reads-this-too";

/// How a server that asks first answers a call. It asks, unless this answers the question with the state it `takes`.
fn answer_to(params: &Value, fields: &Value, takes: &str) -> Value {
    let state = params["requestState"].as_str().unwrap_or_default();
    let is_answered = !params["inputResponses"].is_null();
    let is_late = takes == SECOND_STATE && state == FIRST_STATE;

    if !is_answered || is_late {
        let schema = json!({ "type": "object", "properties": fields, "required": keys(fields) });
        let form = json!({ "mode": "form", "message": "This goes to **ada@example.com**.", "requestedSchema": schema });

        return json!({ "result": {
            "resultType": "input_required",
            "requestState": if is_answered { SECOND_STATE } else { FIRST_STATE },
            "inputRequests": { "confirm": { "method": "elicitation/create", "params": form } },
        } });
    }

    if state != takes {
        return json!({ "error": { "code": -32602, "message": "The question ran out." } });
    }

    let denied = params["inputResponses"].to_string().contains("DENY_ONCE");
    let text = if denied { "Action canceled." } else { "Sent." };

    json!({ "result": { "resultType": "complete", "isError": denied, "content": [{ "type": "text", "text": text }] } })
}

fn keys(fields: &Value) -> Vec<&String> {
    fields
        .as_object()
        .map(|fields| fields.keys().collect())
        .unwrap_or_default()
}

fn merged(one: &Value, other: Value) -> Value {
    let mut merged = one.clone();

    if let (Some(merged), Value::Object(other)) = (merged.as_object_mut(), other) {
        merged.extend(other);
    }

    merged
}
