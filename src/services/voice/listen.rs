//! Turning speech into text. Each provider wants the sound in its own way.

use std::fmt::Write;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use futures_util::StreamExt;
use laravel::http::client::reqwest::redirect::Policy;
use laravel::http::client::{self, Attachment, PendingRequest};
use laravel::time::ToSpan;
use serde_json::{Value, json};

use super::elsewhere;
use crate::models::{ListedModel, Provider};
use crate::services::addresses::{NEEDS_HTTPS, NOT_YOURS};
use crate::services::providers::{Access, OPENROUTER, blames_the_key, is_model_id};

/// The least that any of the providers takes. Gemini counts it after encoding, which adds a third.
pub const MAX_MEGABYTES: usize = 14;
/// For ten minutes. The browser stops there, in `lib/dictation.ts`.
pub const MAX_SECONDS: u32 = 600;
/// As much as fits in a message.
const MAX_CHARS: usize = 20_000;

const MAX_ANSWER_BYTES: usize = 1024 * 1024;
/// For the whole answer, however slowly it trickles in.
const TIMEOUT: Duration = Duration::from_secs(90);

/// The model that listens unless someone picked another one, by the name its provider gives it. Checked
/// on their own pages on 24 December 2026, where none of them had an end date.
pub fn usual_model(provider: Provider) -> Option<ListedModel> {
    let (id, name) = match provider {
        Provider::OpenAi => ("gpt-transcribe", "GPT Transcribe"),
        Provider::OpenRouter => ("openai/gpt-transcribe", "GPT Transcribe"),
        Provider::Gemini => ("gemini-transcribe-1", "Gemini Transcribe 1"),
        Provider::Xai => ("grok-voice-transcribe-2.0", "Grok Voice Transcribe 2.0"),
        // Only its owner knows what's on it, and the others can't listen...
        Provider::Compatible | Provider::Anthropic | Provider::ChatGpt => return None,
    };

    Some(ListedModel {
        id: id.to_owned(),
        name: name.to_owned(),
    })
}

pub fn can_listen(provider: Provider) -> bool {
    provider == Provider::Compatible || usual_model(provider).is_some()
}

/// What a second costs in dollars, where the provider names a price for time.
fn price(provider: Provider, model: &str) -> Option<f64> {
    match (provider, model) {
        (Provider::OpenAi, "gpt-transcribe") => Some(0.0045 / 60.0),
        (Provider::Xai, "grok-voice-transcribe-2.0") => Some(0.10 / 3600.0),
        _ => None,
    }
}

/// A recording, in one of the formats that browsers and messengers make.
pub struct Sound {
    bytes: Vec<u8>,
    format: Format,
    /// How long the browser says it is.
    seconds: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    Webm,
    Mp4,
    Ogg,
    Wav,
}

impl Sound {
    /// Nothing if it's not a recording, whatever its name says.
    pub fn read(bytes: Vec<u8>, seconds: Option<u32>) -> Option<Self> {
        let format = match bytes.get(..12)? {
            [0x1a, 0x45, 0xdf, 0xa3, ..] => Format::Webm,
            [_, _, _, _, b'f', b't', b'y', b'p', ..] => Format::Mp4,
            [b'O', b'g', b'g', b'S', ..] => Format::Ogg,
            [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'A', b'V', b'E'] => Format::Wav,
            _ => return None,
        };

        Some(Self {
            bytes,
            format,
            seconds: seconds.map(|seconds| seconds.clamp(1, MAX_SECONDS)),
        })
    }

    fn file(self) -> Attachment {
        let extension = self.format.extension();

        Attachment::from_data(self.bytes, format!("speech.{extension}")).mime(format!("audio/{}", self.format.kind()))
    }

    fn encoded(&self) -> String {
        BASE64.encode(&self.bytes)
    }
}

impl Format {
    fn extension(self) -> &'static str {
        match self {
            Self::Webm => "webm",
            // Without a picture in it, that's its name...
            Self::Mp4 => "m4a",
            Self::Ogg => "ogg",
            Self::Wav => "wav",
        }
    }

    fn kind(self) -> &'static str {
        match self {
            Self::Mp4 => "mp4",
            other => other.extension(),
        }
    }
}

/// What someone said.
#[derive(Debug)]
pub struct Heard {
    /// Empty if there was nothing to hear.
    pub text: String,
    pub seconds: Option<u32>,
    /// In dollars, if the provider says so or has a price for time.
    pub cost: Option<f64>,
}

/// Have a model write down what's said, or say why that didn't work. It's asked once, and no other
/// provider gets the sound instead. `base` is where the provider is.
pub async fn hear(access: &Access, base: &str, model: &str, sound: Sound) -> Result<Heard, Failure> {
    let host = elsewhere(access, base);
    let name = host.as_deref().unwrap_or_else(|| access.provider.label());
    let said = sound.seconds;
    let request = access.sign(ask(access.provider, base, model, sound));

    let (status, body) = tokio::time::timeout(TIMEOUT, send(name, request))
        .await
        .map_err(|_| format!("{name} took too long to answer."))??;

    if !(200..300).contains(&status) {
        return Err(refused(name, access.provider, status, &body));
    }

    let answer: Value = serde_json::from_slice(&body).map_err(|_| unreadable(name))?;
    let text = clean(&words(access.provider, &answer).ok_or_else(|| unreadable(name))?);

    if text.chars().count() > MAX_CHARS {
        return Err(format!("{name} sent back more than fits in a message.").into());
    }

    let counted = [&answer["usage"]["seconds"], &answer["duration"]]
        .into_iter()
        .find_map(whole_seconds);
    let seconds = counted.or(said);

    Ok(Heard {
        text,
        seconds,
        cost: answer["usage"]["cost"]
            .as_f64()
            .filter(|cost| access.provider == Provider::OpenRouter && cost.is_finite() && *cost >= 0.0)
            .or_else(|| match host {
                None => Some(price(access.provider, model)? * f64::from(seconds?)),
                Some(_) => None,
            }),
    })
}

fn ask(provider: Provider, base: &str, model: &str, sound: Sound) -> PendingRequest {
    match provider {
        // Its own format says who may get the sound: nobody who trains on it...
        Provider::OpenRouter => client::post(format!("{base}/audio/transcriptions")).json(json!({
            "model": model,
            "input_audio": { "data": sound.encoded(), "format": sound.format.extension() },
            "provider": { "data_collection": "deny" },
        })),
        Provider::Gemini => client::post(format!("{base}/interactions")).json(json!({
            "store": false,
            "model": model,
            "input": [{
                "type": "audio",
                "data": sound.encoded(),
                "mime_type": format!("audio/{}", sound.format.extension()),
            }],
        })),
        // It wants the file after everything else, which is where the client puts it...
        Provider::Xai => client::post(format!("{base}/stt"))
            .form([("model", model)])
            .attach("file", sound.file()),
        _ => client::post(format!("{base}/audio/transcriptions"))
            .form([("model", model), ("response_format", "json")])
            .attach("file", sound.file()),
    }
}

async fn send(name: &str, request: PendingRequest) -> Result<(u16, Vec<u8>), String> {
    let response = request
        .header("accept", "application/json")
        .timeout(90.seconds())
        // The sound would go along to wherever it leads...
        .configure_transport(|transport| transport.redirect(Policy::none()))
        .stream()
        .await
        .map_err(|error| {
            let reason = error.to_string();

            match [NOT_YOURS, NEEDS_HTTPS]
                .into_iter()
                .find(|known| reason.contains(known))
            {
                Some(known) => known.to_owned(),
                None => format!("{name} couldn't be reached."),
            }
        })?;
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

/// Why nothing was written down.
#[derive(Debug)]
pub struct Failure {
    pub reason: String,
    /// Whether they can change something about it in Settings.
    pub in_settings: bool,
}

impl From<String> for Failure {
    fn from(reason: String) -> Self {
        Self {
            reason,
            in_settings: false,
        }
    }
}

/// The provider's own words stay out of it, because they can hold the key or the speech.
fn refused(name: &str, provider: Provider, status: u16, body: &[u8]) -> Failure {
    let reason = match status {
        401 | 403 => format!("{name} didn't accept the key. Check it in Settings, under Models."),
        400 if blames_the_key(&String::from_utf8_lossy(body)) => {
            format!("{name} didn't accept the key. Check it in Settings, under Models.")
        }
        402 => format!("There's no credit left at {name}."),
        404 if provider == Provider::OpenRouter => {
            "OpenRouter doesn't have this model, or only from someone who may train on your voice. Choose another one \
             in Settings, under Voice."
                .to_owned()
        }
        404 => format!("{name} doesn't have this model. Choose another one in Settings, under Voice."),
        413 => format!("That's too long for {name}."),
        429 => format!("{name} is limiting how much you can use it. Try again in a minute."),
        300..=499 => {
            format!("{name} couldn't do anything with the recording. Another model may, in Settings under Voice.")
        }
        _ => format!("{name} is having trouble."),
    };

    Failure {
        in_settings: status < 500 && !matches!(status, 413 | 429),
        reason,
    }
}

fn unreadable(name: &str) -> String {
    format!("{name} sent back something unexpected.")
}

fn words(provider: Provider, answer: &Value) -> Option<String> {
    if provider != Provider::Gemini {
        return answer["text"].as_str().map(str::to_owned);
    }

    let mut text = String::new();
    let parts = answer["steps"]
        .as_array()?
        .iter()
        .filter_map(|step| step["content"].as_array())
        .flatten();

    for part in parts {
        let _ = write!(text, "{}", part["text"].as_str().unwrap_or_default());
    }

    Some(text)
}

/// Models answer silence with a lone full stop or a note, so that counts as nothing.
fn clean(text: &str) -> String {
    let text: String = text.chars().filter(|c| *c == '\n' || !c.is_control()).collect();
    let text = text.trim();

    if text.chars().any(char::is_alphanumeric) {
        text.to_owned()
    } else {
        String::new()
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "it's kept within a day"
)]
fn whole_seconds(value: &Value) -> Option<u32> {
    let seconds = value.as_f64().filter(|seconds| (0.0..=86_400.0).contains(seconds))?;

    Some((seconds.ceil() as u32).max(1))
}

/// Ask OpenRouter which models can listen. It tells anyone, so this needs no key.
///
/// Left out are the ones that answer hours later, and the free ones, whose makers may train on what
/// they hear.
pub async fn openrouter_models() -> Option<Vec<ListedModel>> {
    let request = client::get(format!("{OPENROUTER}/models?output_modalities=transcription"));
    let (_, body) = tokio::time::timeout(Duration::from_secs(15), send(Provider::OpenRouter.label(), request))
        .await
        .ok()?
        .ok()
        .filter(|(status, _)| *status == 200)?;
    let answer: Value = serde_json::from_slice(&body).ok()?;

    let listed = answer["data"].as_array()?.iter().filter_map(|entry| {
        let id = entry["id"].as_str()?;
        let listens = entry["architecture"]["output_modalities"]
            .as_array()?
            .iter()
            .any(|kind| kind == "transcription");

        (listens && !id.contains(':') && is_model_id(id)).then(|| ListedModel {
            id: id.to_owned(),
            name: entry["name"].as_str().unwrap_or(id).chars().take(200).collect(),
        })
    });

    Some(listed.take(500).collect())
}
