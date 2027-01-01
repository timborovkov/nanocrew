//! Sends what models are asked and what they answer to an OpenTelemetry service, such as Langfuse, if whoever runs
//! the install set one up.
//!
//! The framework's own traces would have every query and address in them, also the links of shared pages, and would
//! mark the requests that go to strangers' servers. So this only ever sends one span for each answer of a model.
//! A run never waits for it, and never fails because of it.

use std::time::{Duration, Instant};

use laravel::ai::{ContentPart, Message, PendingStep, StepResponse};
use laravel::http::client;
use laravel::http::client::reqwest::redirect::Policy;
use laravel::task;
use laravel::time::Timestamp;
use laravel::time::ToSpan;
use serde_json::{Value, json};
use tokio::sync::Semaphore;
use url::{Url, form_urlencoded};

use crate::config::services::Traces;
use crate::models::Purpose;
use crate::services::{hidden, imports::secrets};

const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Traces that wait to be sent. Any more are dropped, or a service that's down would fill the memory.
const MAX_WAITING: usize = 50;
/// The most of one text, and of all that was asked. The newest messages stay.
const MAX_TEXT: usize = 20_000;
const MAX_ASKED: usize = 200_000;
/// Looking for keys in all of one trace may take this long.
const TIME_TO_CLEAN: Duration = Duration::from_secs(10);
const NOT_CLEANED: &str = "[left out, because it took too long to look for keys in it]";

static WAITING: Semaphore = Semaphore::const_new(MAX_WAITING);

/// Where traces go, and with what.
struct Target {
    address: Url,
    headers: Vec<(String, String)>,
}

/// Nowhere, unless there's an address that works.
fn target() -> Option<Target> {
    let config = laravel::config();
    let traces = config.section::<Traces>();

    if traces.disabled {
        return None;
    }

    let filled = |text: &Option<String>| text.clone().filter(|text| !text.trim().is_empty());
    let address = filled(&traces.traces_endpoint)
        .or_else(|| filled(&traces.endpoint).map(|base| format!("{}/v1/traces", base.trim().trim_end_matches('/'))))?;
    let address = Url::parse(address.trim()).ok()?;

    if !matches!(address.scheme(), "http" | "https") {
        return None;
    }

    Some(Target {
        address,
        headers: filled(&traces.traces_headers)
            .or_else(|| filled(&traces.headers))
            .map(|headers| read_headers(&headers))
            .unwrap_or_default(),
    })
}

/// Who gets to read what models are asked here, if anyone does.
pub fn host() -> Option<String> {
    target()?.address.host_str().map(ToOwned::to_owned)
}

/// `name=value` separated by commas, with odd characters written as `%20`.
fn read_headers(list: &str) -> Vec<(String, String)> {
    list.split(',')
        .filter_map(|header| {
            let (name, value) = header.split_once('=')?;
            // A plus is just one here, and not a space...
            let value = format!("v={}", value.trim().replace('+', "%2B").replace('&', "%26"));
            let (_, value) = form_urlencoded::parse(value.as_bytes()).next()?;

            Some((name.trim().to_owned(), value.into_owned()))
        })
        .collect()
}

/// All answers of one prompt.
#[derive(Clone)]
pub struct Trace {
    id: String,
    /// The conversation it's in, which has many of them.
    session: Option<String>,
    name: String,
    purpose: Purpose,
}

/// One answer that's still to come.
pub struct Asked {
    trace: Trace,
    began: Timestamp,
    provider: String,
    model: String,
    instructions: Option<String>,
    messages: Vec<Value>,
}

impl Trace {
    /// Nothing while no service is set up.
    pub fn begin(name: &str, session: Option<&str>, purpose: Purpose) -> Option<Self> {
        target()?;

        Some(Self {
            id: laravel::str::uuid7().simple().to_string(),
            session: session.map(ToOwned::to_owned),
            name: name.to_owned(),
            purpose,
        })
    }

    pub fn ask(&self, step: &PendingStep) -> Asked {
        let mut room = MAX_ASKED;
        let mut messages: Vec<Value> = step
            .messages
            .iter()
            .rev()
            .map_while(|message| {
                let said = said(message);
                room = room.checked_sub(said.to_string().len())?;

                Some(said)
            })
            .collect();
        messages.reverse();

        Asked {
            trace: self.clone(),
            began: laravel::now().timestamp(),
            provider: step.provider.clone(),
            model: step.model.clone(),
            instructions: step.instructions.as_deref().map(cut),
            messages,
        }
    }
}

impl Asked {
    pub fn answered(self, response: &StepResponse) {
        let mut parts = Vec::new();

        if !response.text.is_empty() {
            parts.push(json!({ "type": "text", "content": cut(&response.text) }));
        }

        for call in &response.tool_calls {
            parts.push(tool_call(&call.id, &call.name, &call.arguments));
        }

        let usage = &response.usage;
        let numbers = [
            ("gen_ai.usage.input_tokens", Some(usage.input_tokens)),
            ("gen_ai.usage.output_tokens", Some(usage.output_tokens)),
            ("gen_ai.usage.cache_read.input_tokens", usage.cache_read_input_tokens),
            (
                "gen_ai.usage.cache_creation.input_tokens",
                usage.cache_write_input_tokens,
            ),
        ]
        .into_iter()
        .filter_map(|(name, count)| Some(attribute(name, json!({ "intValue": count?.to_string() }))))
        .chain([text("gen_ai.response.model", &response.model)])
        .collect();

        self.send(parts, numbers, json!({ "code": 1 }));
    }

    /// What a provider says about it can quote what it was asked, so it's only the kind of error.
    pub fn failed(self, error: &laravel::Error) {
        let kind = error.type_name();

        self.send(
            Vec::new(),
            vec![text("error.type", kind)],
            json!({ "code": 2, "message": kind }),
        );
    }

    fn send(self, answer: Vec<Value>, more: Vec<Value>, status: Value) {
        let Some(target) = target() else { return };
        let ended = laravel::now().timestamp();

        task::spawn(async move {
            let Ok(_place) = WAITING.try_acquire() else {
                tracing::warn!("left out an AI trace, because too many wait to be sent");
                return;
            };
            let Ok(body) = task::spawn_blocking(move || self.export(answer, more, status, ended)).await else {
                return;
            };

            // Never reported as an error, or a service that's down would fill the log...
            if let Err(reason) = deliver(&target, &body).await {
                tracing::warn!(reason, "couldn't send an AI trace");
            }
        });
    }

    fn export(self, mut answer: Vec<Value>, more: Vec<Value>, status: Value, ended: Timestamp) -> Value {
        let until = Instant::now() + TIME_TO_CLEAN;
        let Trace {
            id,
            session,
            name,
            purpose,
        } = self.trace;
        let mut asked = Value::from(self.messages);
        let mut instructions = self
            .instructions
            .map(|text| json!([{ "type": "text", "content": text }]));

        clean(&mut asked, until);
        answer.iter_mut().for_each(|part| clean(part, until));

        if let Some(instructions) = &mut instructions {
            clean(instructions, until);
        }

        let mut attributes = vec![
            text("gen_ai.operation.name", "chat"),
            text("gen_ai.provider.name", &self.provider),
            text("gen_ai.request.model", &self.model),
            text("gen_ai.input.messages", &asked.to_string()),
            text("nanocrew.purpose", purpose_name(purpose)),
            text("langfuse.trace.name", &name),
        ];

        if !answer.is_empty() {
            let said = json!([{ "role": "assistant", "parts": answer }]);
            attributes.push(text("gen_ai.output.messages", &said.to_string()));
        }
        if let Some(instructions) = instructions {
            attributes.push(text("gen_ai.system_instructions", &instructions.to_string()));
        }
        if let Some(session) = session {
            attributes.push(text("gen_ai.conversation.id", &session));
        }
        attributes.extend(more);

        let span_id = &laravel::str::uuid().simple().to_string()[..16];
        let service = laravel::config().section::<Traces>().service.clone();

        json!({ "resourceSpans": [{
            "resource": { "attributes": [text("service.name", &service), text("service.version", VERSION)] },
            "scopeSpans": [{
                "scope": { "name": "nanocrew", "version": VERSION },
                "spans": [{
                    "traceId": id,
                    "spanId": span_id,
                    "name": format!("chat {}", self.model),
                    // It asks another server...
                    "kind": 3,
                    "startTimeUnixNano": self.began.as_nanosecond().to_string(),
                    "endTimeUnixNano": ended.as_nanosecond().to_string(),
                    "attributes": attributes,
                    "status": status,
                }],
            }],
        }] })
    }
}

/// Try once more after a moment, and then let it go.
async fn deliver(target: &Target, body: &Value) -> Result<(), String> {
    let mut answer = Err(String::new());

    for wait in [0, 5] {
        tokio::time::sleep(Duration::from_secs(wait)).await;

        let mut request = client::post(target.address.as_str())
            .json(body)
            // The key would go along to wherever it leads...
            .configure_transport(|transport| transport.redirect(Policy::none()))
            .total_timeout(15.seconds());

        for (name, value) in &target.headers {
            request = request.header(name.as_str(), value.as_str());
        }

        answer = match request.await {
            Ok(response) if response.successful() => return Ok(()),
            Ok(response) if response.client_error() && response.status() != 429 => {
                return Err(format!("the service answered {}", response.status()));
            }
            Ok(response) => Err(format!("the service answered {}", response.status())),
            Err(_) => Err("the service couldn't be reached".to_owned()),
        };
    }

    answer
}

fn text(name: &str, value: &str) -> Value {
    attribute(name, json!({ "stringValue": value }))
}

fn attribute(name: &str, value: Value) -> Value {
    json!({ "key": name, "value": value })
}

fn purpose_name(purpose: Purpose) -> &'static str {
    match purpose {
        Purpose::Work => "work",
        Purpose::Check => "check",
        Purpose::Summary => "summary",
        Purpose::Tidy => "tidy",
        Purpose::Listen => "listen",
        Purpose::Speak => "speak",
        Purpose::Call => "call",
        Purpose::Test => "test",
        Purpose::Talk => "talk",
        Purpose::Draw => "draw",
    }
}

/// A message as OpenTelemetry writes it down. Pictures and files are only named, and thinking is left out.
fn said(message: &Message) -> Value {
    let parts: Vec<Value> = message
        .content
        .iter()
        .filter_map(|part| match part {
            ContentPart::Text { text } => Some(json!({ "type": "text", "content": cut(text) })),
            ContentPart::Attachment(_) => Some(json!({ "type": "text", "content": "[a file]" })),
            ContentPart::ToolCall(call) => Some(tool_call(&call.id, &call.name, &call.arguments)),
            ContentPart::ToolResult(result) => Some(json!({
                "type": "tool_call_response",
                "id": result.id,
                "response": cut(&result.output.as_text()),
            })),
            _ => None,
        })
        .collect();

    json!({ "role": message.role, "parts": parts })
}

/// Its input stays one text, because a key is easier to tell with its name beside it.
fn tool_call(id: &str, name: &str, input: &Value) -> Value {
    json!({ "type": "tool_call", "id": id, "name": name, "arguments": cut(&input.to_string()) })
}

fn cut(text: &str) -> String {
    match text.char_indices().nth(MAX_TEXT) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

/// Leave out what looks like a key, in every text there is.
fn clean(value: &mut Value, until: Instant) {
    match value {
        Value::String(text) => {
            // First, because a character nobody can see could keep a key from being found...
            *text = hidden::strip(text);

            if secrets::leave_out(text, until).is_none() {
                NOT_CLEANED.clone_into(text);
            }
        }
        Value::Array(values) => values.iter_mut().for_each(|value| clean(value, until)),
        Value::Object(fields) => fields.values_mut().for_each(|value| clean(value, until)),
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers_are_read_as_opentelemetry_writes_them() {
        assert_eq!(
            read_headers("Authorization=Basic%20cGs6c2s+/w==, x-version = 4,odd"),
            [
                ("Authorization".to_owned(), "Basic cGs6c2s+/w==".to_owned()),
                ("x-version".to_owned(), "4".to_owned()),
            ]
        );
    }

    #[test]
    fn a_key_with_something_hidden_in_it_is_left_out_too() {
        let key = format!("ghp_{}", "a1B2c3D4e5F6".repeat(3));
        let mut value = Value::String(format!("It is {}\u{200b}{} now.", &key[..10], &key[10..]));
        clean(&mut value, Instant::now() + std::time::Duration::from_secs(5));
        let text = value.as_str().unwrap_or_default();

        assert!(text.starts_with("It is") && !text.contains(&key[10..]), "{text}");
    }
}
