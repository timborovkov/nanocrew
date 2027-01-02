use std::time::Duration;

use futures_util::StreamExt;
use laravel::ai::ProviderTarget;
use laravel::config::ai::{Anthropic, Gemini, OpenAi, OpenAiCompatible, Xai};
use laravel::http::client::{self, Client, ConnectionError, PendingRequest};
use laravel::time::{SignedDuration, Timestamp, ToSpan};
use serde::Serialize;
use serde_json::Value;

use crate::ai::chatgpt::ChatGpt;
use crate::models::{ListedModel, Provider};
use crate::services::addresses::{Address, NEEDS_HTTPS, NOT_YOURS};
use crate::services::chatgpt::{self, Account};

pub const OPENROUTER: &str = "https://openrouter.ai/api/v1";

/// OpenRouter lists hundreds of models in about a megabyte.
const MAX_LIST_BYTES: usize = 8 * 1024 * 1024;
/// For the whole answer, however slowly it trickles in.
const LIST_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_MODELS: usize = 2_000;
const MAX_MODEL_ID_CHARS: usize = 200;

/// Parts of the names of models that can't hold a conversation. Providers list them with the rest.
const NOT_FOR_CHAT: [&str; 18] = [
    "embedding",
    "tts",
    "whisper",
    "transcribe",
    "moderation",
    "image",
    "imagine",
    "video",
    "audio",
    "realtime",
    "-live",
    "voice",
    "nano-banana",
    "lyria",
    "dall-e",
    "sora",
    "babbage",
    "davinci",
];

/// What it takes to reach a provider.
#[derive(Clone)]
pub struct Access {
    pub provider: Provider,
    /// Only for a [`Provider::Compatible`] server.
    pub address: Option<Address>,
    pub key: Option<String>,
    /// Whose plan it is. Only for a [`Provider::ChatGpt`] sign-in that isn't saved yet.
    pub account: Option<Account>,
}

/// What a provider says is left on a key, in dollars.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Allowance {
    /// Empty when nothing limits the key.
    pub limit: Option<Limit>,
    pub spent_today: f64,
    pub spent_this_week: f64,
    pub spent_this_month: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Limit {
    pub total: f64,
    pub left: f64,
    /// `daily`, `weekly` or `monthly`, or nothing if it never starts over.
    pub resets: Option<String>,
}

/// Why a provider couldn't be connected, and the form field to say it next to.
#[derive(Debug, PartialEq, Eq)]
pub struct Refusal {
    pub field: &'static str,
    pub message: String,
    /// Whether the provider doesn't take the key any more, and not only right now or for this.
    pub refuses_key: bool,
}

/// When a key ends, as far as anyone knows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ends {
    pub at: Option<Timestamp>,
    /// Whether someone typed it, rather than the provider saying so.
    pub typed: bool,
}

impl Ends {
    /// What the provider says counts for more than what someone typed.
    pub fn or(self, typed: Self) -> Self {
        if self.at.is_some() { self } else { typed }
    }

    /// Whether that's what was known before. Saving a time can cut off its smallest parts.
    pub fn is_at(self, known: Option<Timestamp>) -> bool {
        match (self.at, known) {
            (Some(at), Some(known)) => at.duration_since(known).abs() < SignedDuration::from_mins(1),
            (at, known) => at == known,
        }
    }
}

/// A provider that answered.
pub struct Connected {
    pub access: Access,
    /// Empty if the server doesn't list its models, which also means the key wasn't checked.
    pub models: Option<Vec<ListedModel>>,
    pub ends: Ends,
}

impl Connected {
    /// When it ends, by what someone typed, unless its provider said so.
    pub fn or_ends(self, typed: Ends) -> Self {
        Self {
            ends: self.ends.or(typed),
            ..self
        }
    }
}

impl Refusal {
    pub fn key(message: impl Into<String>) -> Self {
        Self {
            field: "key",
            message: message.into(),
            refuses_key: false,
        }
    }

    fn of_the_key(message: impl Into<String>) -> Self {
        Self {
            refuses_key: true,
            ..Self::key(message)
        }
    }

    pub fn address(message: impl Into<String>) -> Self {
        Self {
            field: "address",
            message: message.into(),
            refuses_key: false,
        }
    }
}

impl Access {
    /// The provider to run a nano with, filed under `name` in its conversation.
    pub fn target(&self, name: String, connection_id: u64) -> ProviderTarget {
        let key = self.key.clone().unwrap_or_default();

        let target = match self.provider {
            Provider::Anthropic => ProviderTarget::from(Anthropic::with_api_key(key)),
            Provider::OpenAi => OpenAi::with_api_key(key).into(),
            Provider::ChatGpt => ProviderTarget::custom(ChatGpt { connection_id }),
            Provider::Gemini => Gemini::with_api_key(key).into(),
            Provider::Xai => Xai::with_api_key(key).into(),
            Provider::OpenRouter => OpenAiCompatible::new(OPENROUTER).api_key(key).into(),
            Provider::Compatible => {
                let mut server = OpenAiCompatible::new(self.server());

                if let Some((name, value)) = self.address.as_ref().map(Address::guard) {
                    server = server.header(name, value);
                }

                match &self.key {
                    Some(key) => server.api_key(key).into(),
                    None => server.into(),
                }
            }
        };

        target.with_name(name)
    }

    /// The model the framework picks for this provider, if it has an opinion.
    pub fn usual_model(&self) -> Option<String> {
        match self.provider {
            Provider::Anthropic => Some(Anthropic::default().default_model),
            Provider::OpenAi => Some(OpenAi::default().default_model),
            Provider::Gemini => Some(Gemini::default().default_model),
            Provider::Xai => Some(Xai::default().default_model),
            Provider::ChatGpt | Provider::OpenRouter | Provider::Compatible => None,
        }
    }

    /// Ask the provider for its models, which also shows whether the key works.
    pub async fn connect(self) -> Result<Connected, Refusal> {
        // Its model list is public, so ask about the key first...
        let ends = if self.provider == Provider::OpenRouter {
            self.fetch(&format!("{OPENROUTER}/key")).await?.check(&self)?.ends()
        } else {
            Ends::default()
        };

        let answer = self.fetch(&self.list_url()).await?;

        if self.provider == Provider::Compatible && answer.status == 404 {
            return self.connect_without_a_list().await;
        }

        let models = answer.check(&self)?.models(self.provider);

        match models {
            Some(models) => Ok(Connected {
                access: self,
                models: Some(models),
                ends,
            }),
            None if self.provider == Provider::Compatible => Err(Refusal::address(
                "That address doesn't answer like an OpenAI-compatible server. It usually ends in /v1.",
            )),
            None => Err(Refusal::key(format!(
                "{} sent back something unexpected. Try again in a minute.",
                self.provider.label()
            ))),
        }
    }

    /// Someone may have left out `/v1`, and some servers don't list their models at all.
    async fn connect_without_a_list(self) -> Result<Connected, Refusal> {
        let Some(address) = self.address.as_ref().and_then(Address::with_version) else {
            return Ok(Connected {
                access: self,
                models: None,
                ends: Ends::default(),
            });
        };

        let versioned = Self {
            address: Some(address),
            ..self
        };
        let answer = versioned.fetch(&versioned.list_url()).await?;

        match answer.check(&versioned)?.models(Provider::Compatible) {
            Some(models) => Ok(Connected {
                access: versioned,
                models: Some(models),
                ends: Ends::default(),
            }),
            None => Err(Refusal::address("Nothing at that address answers like a model server.")),
        }
    }

    /// Find out whether a key still works, and when it ends. Only OpenRouter tells, so nothing for the others.
    pub async fn ends(self) -> Result<Option<Ends>, Refusal> {
        if self.provider == Provider::OpenRouter {
            let answer = self.fetch(&format!("{OPENROUTER}/key")).await?.check(&self)?;

            return Ok(Some(answer.ends()));
        }

        self.connect().await.map(|_| None)
    }

    /// Ask what's left on the key. Only OpenRouter tells a normal key.
    pub async fn allowance(&self) -> Option<Allowance> {
        let answer = self.fetch(&format!("{OPENROUTER}/key")).await.ok()?.check(self).ok()?;
        let body: Value = serde_json::from_slice(&answer.body).ok()?;
        let key = &body["data"];
        // The one that runs out first, which can also be set for a whole workspace...
        let budget = &key["effective_budget"];
        let (total, left, resets) = if budget.is_object() {
            (
                &budget["limit_usd"],
                &budget["remaining_usd"],
                &budget["reset_interval"],
            )
        } else {
            (&key["limit"], &key["limit_remaining"], &key["limit_reset"])
        };

        Some(Allowance {
            limit: total.as_f64().zip(left.as_f64()).map(|(total, left)| Limit {
                total,
                left: left.max(0.0),
                resets: resets.as_str().map(str::to_owned),
            }),
            spent_today: key["usage_daily"].as_f64()?,
            spent_this_week: key["usage_weekly"].as_f64()?,
            spent_this_month: key["usage_monthly"].as_f64()?,
        })
    }

    fn server(&self) -> &str {
        self.address.as_ref().map_or("", |address| &address.url)
    }

    fn list_url(&self) -> String {
        let base = self.base();

        match self.provider {
            Provider::Anthropic => format!("{base}/models?limit=1000"),
            Provider::Gemini => format!("{base}/models?pageSize=1000"),
            _ => format!("{base}/models"),
        }
    }

    /// Where the provider's API is.
    pub fn base(&self) -> String {
        match self.provider {
            Provider::Anthropic => Anthropic::default().base_url,
            Provider::OpenAi => OpenAi::default().base_url,
            Provider::ChatGpt => chatgpt::API.to_owned(),
            Provider::Gemini => Gemini::default().base_url,
            Provider::Xai => Xai::default().base_url,
            Provider::OpenRouter => OPENROUTER.to_owned(),
            Provider::Compatible => self.server().to_owned(),
        }
    }

    pub fn sign(&self, request: PendingRequest) -> PendingRequest {
        let request = match &self.address {
            Some(address) => {
                let (name, value) = address.guard();
                request.header(name, value)
            }
            None => request,
        };

        match (&self.key, self.provider) {
            (None, _) => request,
            (Some(key), Provider::Anthropic) => request
                .header("x-api-key", key)
                .header("anthropic-version", Anthropic::default().version),
            (Some(key), Provider::Gemini) => request.header("x-goog-api-key", key),
            (Some(key), _) => request.header("authorization", format!("Bearer {key}")),
        }
    }

    async fn fetch(&self, url: &str) -> Result<Answer, Refusal> {
        let sent = async {
            let response = self.sign(client::get(url)).stream().await?;
            let status = response.status().as_u16();
            let mut chunks = response.chunks();
            let mut body = Vec::new();

            while let Some(chunk) = chunks.next().await {
                body.extend_from_slice(&chunk?);

                if body.len() > MAX_LIST_BYTES {
                    body.clear();
                    break;
                }
            }

            Ok::<_, client::Error>(Answer { status, body })
        };

        match tokio::time::timeout(LIST_TIMEOUT, sent).await {
            Ok(answer) => answer.map_err(|error| self.unreachable(&error.to_string())),
            Err(_) => Err(self.unreachable("")),
        }
    }

    fn unreachable(&self, reason: &str) -> Refusal {
        if self.provider != Provider::Compatible {
            return Refusal::key(format!("Nanocrew couldn't reach {}.", self.provider.label()));
        }

        match [NOT_YOURS, NEEDS_HTTPS]
            .into_iter()
            .find(|known| reason.contains(known))
        {
            Some(known) => Refusal::address(known),
            None => Refusal::address("Nanocrew couldn't reach that address."),
        }
    }
}

tokio::task_local! {
    static ASKING_A_MODEL: ();
}

/// Ask a model, which may be silent for minutes. Otherwise a request without a limit of its own would end after
/// the HTTP client's usual 30 seconds, and a nano's would wait half an hour for a connection that went dead.
pub async fn patiently<T>(asking: impl Future<Output = T>) -> T {
    ASKING_A_MODEL.scope((), asking).await
}

/// Have a client wait longer for what's asked [`patiently`].
pub fn patient(client: Client) -> Client {
    client.before_sending(|request| match ASKING_A_MODEL.try_with(|()| ()) {
        Ok(()) => request.timeout(5.minutes()),
        Err(_) => request,
    })
}

/// What a run says when its provider can't be reached.
pub fn unreachable(error: &ConnectionError) -> &'static str {
    let reason = error.to_string();

    [NOT_YOURS, NEEDS_HTTPS]
        .into_iter()
        .find(|known| reason.contains(known))
        .unwrap_or("Nanocrew couldn't reach the model's provider. Try again in a minute.")
}

struct Answer {
    status: u16,
    body: Vec<u8>,
}

impl Answer {
    /// Say what went wrong without repeating the provider, because its words can hold the key.
    fn check(self, access: &Access) -> Result<Self, Refusal> {
        let name = access.provider.label();
        let custom = access.provider == Provider::Compatible;

        match self.status {
            200..=299 => Ok(self),
            300..=399 if custom => Err(Refusal::address(
                "That address redirects somewhere else. Use the one it ends up at.",
            )),
            401 if access.provider == Provider::ChatGpt => Err(Refusal::key(chatgpt::ENDED)),
            403 if access.provider == Provider::ChatGpt => Err(Refusal::key(
                "OpenAI doesn't let this ChatGPT plan be used in other apps.",
            )),
            401 if access.key.is_none() => Err(Refusal::key("This server needs a key.")),
            status if refuses_key(access.provider, status, &String::from_utf8_lossy(&self.body)) => {
                Err(Refusal::of_the_key("That key didn't work. Check it and try again."))
            }
            401 => Err(Refusal::key("That key didn't work. Check it and try again.")),
            400 if self.blames_the_key() => Err(Refusal::key("That key didn't work. Check it and try again.")),
            403 => Err(Refusal::key(
                "That key isn't allowed to list models. Allow it to, or use another key.",
            )),
            404 if custom => Err(Refusal::address("Nothing at that address answers like a model server.")),
            429 => Err(Refusal::key("Too many requests with that key. Try again in a minute.")),
            _ if custom => Err(Refusal::address("That server isn't working properly right now.")),
            _ => Err(Refusal::key(format!(
                "{name} isn't working properly right now. Try again in a minute."
            ))),
        }
    }

    fn blames_the_key(&self) -> bool {
        blames_the_key(&String::from_utf8_lossy(&self.body))
    }

    /// When OpenRouter says that the key ends.
    fn ends(&self) -> Ends {
        let body: Value = serde_json::from_slice(&self.body).unwrap_or_default();

        Ends {
            at: body["data"]["expires_at"].as_str().and_then(|at| at.parse().ok()),
            typed: false,
        }
    }

    /// The models that can chat, newest first where the provider says when they came out.
    fn models(&self, provider: Provider) -> Option<Vec<ListedModel>> {
        let body: Value = serde_json::from_slice(&self.body).ok()?;
        let listed = body
            .get("data")
            .or_else(|| body.get("models"))
            .unwrap_or(&body)
            .as_array()?;

        let mut models: Vec<(i64, ListedModel)> = listed
            .iter()
            .filter(|entry| can_chat(entry, provider))
            .filter_map(|entry| {
                let created = entry.get("created").and_then(Value::as_i64).unwrap_or_default();

                Some((created, read_model(entry)?))
            })
            .collect();

        models.sort_by_key(|(created, _)| std::cmp::Reverse(*created));
        models.truncate(MAX_MODELS);

        Some(models.into_iter().map(|(_, model)| model).collect())
    }
}

/// xAI and Gemini answer a wrong key with a 400.
pub fn blames_the_key(text: &str) -> bool {
    let text = text.to_ascii_lowercase();

    text.contains("api key") || text.contains("api_key_invalid")
}

/// Whether a provider doesn't take a key any more. One that may not do this, has no credit left or asks for too much
/// still works for the rest, and OpenAI also says 401 when a key lacks a permission. OpenRouter passes on what the
/// company behind a model says, which can be about a key that someone saved there.
pub fn refuses_key(provider: Provider, status: u16, text: &str) -> bool {
    let text = text.to_ascii_lowercase();

    match status {
        401 => !["scope", "permission", "provider returned error"]
            .iter()
            .any(|known| text.contains(known)),
        400 => matches!(provider, Provider::Gemini | Provider::Xai) && blames_the_key(&text),
        _ => false,
    }
}

/// What a failed request says about the key it was made with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyTrouble {
    #[default]
    None,
    /// It may be the key, or only what was asked of it. That it keeps happening tells.
    Unsure,
    /// The provider doesn't take it any more.
    Refused,
}

/// A limit, an empty account and a provider that's down say nothing about the key, because they pass.
pub fn key_trouble(provider: Provider, status: u16, text: &str) -> KeyTrouble {
    let text = text.to_ascii_lowercase();
    // OpenRouter also says 403 about what someone wrote...
    let is_about_something_else = ["rate limit", "moderation", "flagged", "credit", "billing"]
        .iter()
        .any(|known| text.contains(known));

    match status {
        _ if refuses_key(provider, status, &text) => KeyTrouble::Refused,
        401 | 403 if !is_about_something_else => KeyTrouble::Unsure,
        _ => KeyTrouble::None,
    }
}

fn can_chat(entry: &Value, provider: Provider) -> bool {
    let includes = |field: &str, value: &str| {
        entry
            .get(field)
            .and_then(Value::as_array)
            .is_none_or(|items| items.iter().any(|item| item == value))
    };

    match provider {
        // Nanos can't work without tools...
        Provider::OpenRouter => includes("supported_parameters", "tools"),
        Provider::Gemini => includes("supportedGenerationMethods", "generateContent") && is_named_for_chat(entry),
        // It lists some that only its own apps show...
        Provider::ChatGpt => entry["visibility"] == "list",
        Provider::OpenAi | Provider::Xai => is_named_for_chat(entry),
        Provider::Anthropic | Provider::Compatible => true,
    }
}

fn is_named_for_chat(entry: &Value) -> bool {
    let id = model_id(entry).unwrap_or_default();

    !NOT_FOR_CHAT.iter().any(|part| id.contains(part))
}

fn model_id(entry: &Value) -> Option<&str> {
    let id = entry
        .get("id")
        .or_else(|| entry.get("slug"))
        .or_else(|| entry.get("name"))?
        .as_str()?;

    // Gemini lists `models/gemini-…` and takes `gemini-…`...
    Some(id.strip_prefix("models/").unwrap_or(id))
}

fn read_model(entry: &Value) -> Option<ListedModel> {
    let id = model_id(entry).filter(|id| is_model_id(id))?;
    let name = ["display_name", "displayName", "name"]
        .iter()
        .find_map(|field| entry.get(field)?.as_str())
        .filter(|name| !name.starts_with("models/") && !name.trim().is_empty())
        .unwrap_or(id);

    Some(ListedModel {
        id: id.to_owned(),
        name: name.chars().take(MAX_MODEL_ID_CHARS).collect(),
        window: window(entry),
    })
}

/// How much a model can read, by the names that OpenRouter, vLLM, LM Studio, llama.cpp and others give it. What
/// a server loaded it with counts for more than what it was made for.
fn window(entry: &Value) -> Option<u64> {
    [
        "/loaded_context_length",
        "/max_model_len",
        "/context_length",
        "/context_window",
        "/meta/n_ctx",
        "/max_context_length",
    ]
    .iter()
    .find_map(|field| entry.pointer(field)?.as_u64())
    .filter(|window| *window >= 1_000)
}

pub fn is_model_id(id: &str) -> bool {
    !id.is_empty()
        && id.chars().count() <= MAX_MODEL_ID_CHARS
        && !id.chars().any(|c| c.is_control() || c.is_whitespace())
}
