//! Turning speech into text. Each provider wants the sound in its own way.

use std::fmt::Write;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use laravel::http::client::{self, Attachment, PendingRequest};
use serde_json::{Value, json};

use super::{Failure, Part, elsewhere, refused, send, unreadable};
use crate::models::Provider;
use crate::services::providers::Access;

/// The least that any of the providers takes. Gemini counts it after encoding, which adds a third.
pub const MAX_MEGABYTES: usize = 14;
/// For ten minutes. The browser stops there, in `lib/dictation.ts`.
pub const MAX_SECONDS: u32 = 600;
/// As much as fits in a message.
const MAX_CHARS: usize = 20_000;

/// For the whole answer, however slowly it trickles in.
const TIMEOUT: Duration = Duration::from_secs(90);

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

    pub(super) fn into_bytes(self) -> Vec<u8> {
        self.bytes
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
        return Err(refused(Part::Listen, name, access.provider, status, &body));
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
pub(super) fn clean(text: &str) -> String {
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
