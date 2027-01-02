//! Speech and the services that understand it or make it. Sound is only passed on, never kept on disk or
//! logged.

pub mod here;
pub mod listen;
pub mod live;
pub mod prose;
pub mod readings;
pub mod realtime;
pub mod speak;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::StreamExt;
use laravel::container::singleton;
use laravel::http::client::reqwest::redirect::Policy;
use laravel::http::client::{self, PendingRequest};
use laravel::time::ToSpan;
use serde_json::Value;
use url::Url;

use crate::models::{ListedModel, Provider};
use crate::services::addresses::{NEEDS_HTTPS, NOT_YOURS};
use crate::services::providers::{Access, KeyTrouble, OPENROUTER, blames_the_key, is_model_id, key_trouble};

const MAX_ANSWER_BYTES: usize = 1024 * 1024;

/// How many recordings of one person are written down at the same time. Each is in memory more than once.
const MAX_RECORDINGS: usize = 2;

/// How much a provider does for each person right now, so nobody has it do too much at once.
#[derive(Clone)]
pub struct Turns {
    taken: Arc<Mutex<HashMap<u64, usize>>>,
    most: usize,
}

/// One person's place, until it's dropped.
pub struct Turn {
    turns: Turns,
    user_id: u64,
}

impl Turns {
    pub fn at_most(most: usize) -> Self {
        Self {
            taken: Arc::default(),
            most,
        }
    }

    /// Nothing if they have enough going on already.
    pub fn take(&self, user_id: u64) -> Option<Turn> {
        let mut taken = self.lock();
        let count = taken.entry(user_id).or_default();

        if *count >= self.most {
            return None;
        }

        *count += 1;

        Some(Turn {
            turns: self.clone(),
            user_id,
        })
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<u64, usize>> {
        self.taken.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let mut taken = self.turns.lock();

        if let Some(count) = taken.get_mut(&self.user_id) {
            *count -= 1;

            if *count == 0 {
                taken.remove(&self.user_id);
            }
        }
    }
}

/// What a model does with speech.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// Turns it into text.
    Listen,
    /// Makes it from text.
    Speak,
}

impl Part {
    /// The model that does it unless someone picked another one, by the name its provider gives it.
    /// Checked on their own pages on 24 December 2026, where none of them had an end date. All of
    /// OpenAI's speaking ones do, in January.
    pub fn usual_model(self, provider: Provider) -> Option<ListedModel> {
        let (id, name) = match (self, provider) {
            (Self::Listen, Provider::OpenAi) => ("gpt-transcribe", "GPT Transcribe"),
            (Self::Listen, Provider::OpenRouter) => ("openai/gpt-transcribe", "GPT Transcribe"),
            (Self::Listen, Provider::Gemini) => ("gemini-transcribe-1", "Gemini Transcribe 1"),
            (Self::Listen, Provider::Xai) => ("grok-voice-transcribe-2.0", "Grok Voice Transcribe 2.0"),
            (Self::Speak, Provider::OpenRouter) => ("google/gemini-3.8-flash-lite-tts", "Gemini 3.8 Flash Lite TTS"),
            (Self::Speak, Provider::Gemini) => ("gemini-3.8-flash-lite-tts", "Gemini 3.8 Flash Lite TTS"),
            (Self::Speak, Provider::Xai) => ("grok-voice-tts-1.0", "Grok Voice TTS 1.0"),
            // Only its owner knows what's on a server of their own, and the others can't...
            _ => return None,
        };

        Some(ListedModel {
            id: id.to_owned(),
            name: name.to_owned(),
            ..ListedModel::default()
        })
    }

    /// Which provider does it if someone has several and picked none. Gemini is last, because without a
    /// paid account, Google may use what it gets to improve its products.
    pub fn order(self) -> &'static [Provider] {
        match self {
            Self::Listen => &[Provider::OpenAi, Provider::OpenRouter, Provider::Xai, Provider::Gemini],
            Self::Speak => &[Provider::OpenRouter, Provider::Xai, Provider::Gemini],
        }
    }

    pub fn can(self, provider: Provider) -> bool {
        provider == Provider::Compatible || self.usual_model(provider).is_some()
    }

    /// Whether a model on someone's own server is named like one that does this.
    pub fn suits(self, id: &str) -> bool {
        let id = id.to_ascii_lowercase();
        let parts: &[&str] = match self {
            Self::Listen => &["whisper", "transcri", "asr", "stt", "parakeet"],
            Self::Speak => &["tts", "kokoro", "speech", "voice", "orpheus", "chatterbox", "piper"],
        };

        parts.iter().any(|part| id.contains(part))
    }
}

/// Ask OpenRouter which models can do this. It tells anyone, so this needs no key.
///
/// Left out are the ones that answer hours later, and the free ones, whose makers may train on what
/// they get.
pub async fn openrouter_models(part: Part) -> Option<Vec<ListedModel>> {
    let wanted = match part {
        Part::Listen => "transcription",
        Part::Speak => "speech",
    };
    let name = Provider::OpenRouter.label();
    let answer = get(
        name,
        client::get(format!("{OPENROUTER}/models?output_modalities={wanted}")),
    )
    .await?;

    let listed = answer["data"].as_array()?.iter().filter_map(|entry| {
        let id = entry["id"].as_str()?;
        let does = entry["architecture"]["output_modalities"]
            .as_array()?
            .iter()
            .any(|kind| kind == wanted);

        (does && !id.contains(':') && is_model_id(id)).then(|| ListedModel {
            id: id.to_owned(),
            name: entry["name"].as_str().unwrap_or(id).chars().take(200).collect(),
            ..ListedModel::default()
        })
    });

    Some(listed.take(500).collect())
}

/// Read something small that isn't worth an error.
pub(in crate::services) async fn get(name: &str, request: PendingRequest) -> Option<Value> {
    let (_, body) = tokio::time::timeout(Duration::from_secs(15), send(name, request))
        .await
        .ok()?
        .ok()
        .filter(|(status, _)| *status == 200)?;

    serde_json::from_slice(&body).ok()
}

/// The host a provider's key is used at, if that's not the provider's own. Nobody here knows who runs it,
/// or what it costs.
pub fn elsewhere(access: &Access, base: &str) -> Option<String> {
    if base.trim_end_matches('/') == access.base().trim_end_matches('/') {
        return None;
    }

    let place = Url::parse(base).ok().and_then(|url| {
        let host = url.host_str()?;

        Some(
            url.port()
                .map_or_else(|| host.to_owned(), |port| format!("{host}:{port}")),
        )
    });

    Some(place.unwrap_or_else(|| "another server".to_owned()))
}

/// Ask for something that fits in memory, and get its status with it.
async fn send(name: &str, request: PendingRequest) -> Result<(u16, Vec<u8>), String> {
    let response = request
        .header("accept", "application/json")
        .timeout(90.seconds())
        // The sound would go along to wherever it leads...
        .configure_transport(|transport| transport.redirect(Policy::none()))
        .stream()
        .await
        .map_err(|error| unreachable(name, &error))?;
    let status = response.status().as_u16();
    let mut chunks = response.chunks();
    let mut body = Vec::new();

    while let Some(chunk) = chunks.next().await {
        body.extend_from_slice(&chunk.map_err(|_| format!("{name} broke off its answer."))?);

        if body.len() > MAX_ANSWER_BYTES {
            return Err(format!("{name} sent back too much."));
        }
    }

    Ok((status, body))
}

pub(in crate::services) fn unreachable(name: &str, error: &client::Error) -> String {
    let reason = error.to_string();

    match [NOT_YOURS, NEEDS_HTTPS]
        .into_iter()
        .find(|known| reason.contains(known))
    {
        Some(known) => known.to_owned(),
        None => format!("{name} couldn't be reached."),
    }
}

/// Why nothing came of it.
#[derive(Clone, Debug)]
pub struct Failure {
    pub reason: String,
    /// Whether they can change something about it in Settings.
    pub in_settings: bool,
    pub key_trouble: KeyTrouble,
}

impl From<String> for Failure {
    fn from(reason: String) -> Self {
        Self {
            reason,
            in_settings: false,
            key_trouble: KeyTrouble::None,
        }
    }
}

/// The provider's own words stay out of it, because they can hold the key or what was said.
fn refused(part: Part, name: &str, provider: Provider, status: u16, body: &[u8]) -> Failure {
    let reason = match status {
        401 | 403 => format!("{name} didn't accept the key. Check it in Settings, under Models."),
        400 if blames_the_key(&String::from_utf8_lossy(body)) => {
            format!("{name} didn't accept the key. Check it in Settings, under Models.")
        }
        402 => format!("There's no credit left at {name}."),
        404 if provider == Provider::OpenRouter => {
            let what = match part {
                Part::Listen => "your voice",
                Part::Speak => "the text",
            };

            format!(
                "OpenRouter doesn't have this model, or only from someone who may train on {what}. Choose another one \
                 in Settings, under Voice."
            )
        }
        404 => format!("{name} doesn't have this model. Choose another one in Settings, under Voice."),
        413 => format!("That's too long for {name}."),
        429 => format!("{name} is limiting how much you can use it. Try again in a minute."),
        300..=499 => match part {
            Part::Listen => {
                format!("{name} couldn't do anything with the recording. Another model may, in Settings under Voice.")
            }
            Part::Speak => {
                format!("{name} couldn't read this. Another voice or model may, in Settings under Voice.")
            }
        },
        _ => format!("{name} is having trouble."),
    };

    Failure {
        in_settings: status < 500 && !matches!(status, 413 | 429),
        key_trouble: key_trouble(provider, status, &String::from_utf8_lossy(body)),
        reason,
    }
}

fn unreadable(name: &str) -> String {
    format!("{name} sent back something unexpected.")
}

#[singleton]
async fn turns() -> laravel::Result<Turns> {
    Ok(Turns::at_most(MAX_RECORDINGS))
}
