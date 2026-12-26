//! Turning text into speech. Each provider has its own way, and sends the sound in its own format.

use std::time::{Duration, Instant};

use axum::body::Bytes;
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use futures_util::StreamExt;
use laravel::http::client::reqwest::redirect::Policy;
use laravel::http::client::{self, PendingRequest};
use laravel::time::ToSpan;
use serde_json::{Value, json};

use super::readings::{Kind, Sound};
use super::{Failure, Part, elsewhere, get, refused, unreachable, unreadable};
use crate::models::{ListedModel, Provider};
use crate::services::providers::{Access, OPENROUTER, is_model_id};

/// For a whole piece, however slowly it trickles in.
const TIMEOUT: Duration = Duration::from_secs(60);
/// More than a minute and a half, in the largest format that's asked for.
const MAX_BYTES: usize = 10 * 1024 * 1024;
const MAX_REFUSAL_BYTES: usize = 64 * 1024;
/// Every model that sends samples does it at this rate, except where it says so.
const RATE: u32 = 24_000;

/// Google's voices. They speak every language, which they hear from the text.
const GEMINI_VOICES: [&str; 30] = [
    "Achernar",
    "Achird",
    "Algenib",
    "Algieba",
    "Alnilam",
    "Aoede",
    "Autonoe",
    "Callirrhoe",
    "Charon",
    "Despina",
    "Enceladus",
    "Erinome",
    "Fenrir",
    "Gacrux",
    "Iapetus",
    "Kore",
    "Laomedeia",
    "Leda",
    "Orus",
    "Puck",
    "Pulcherrima",
    "Rasalgethi",
    "Sadachbia",
    "Sadaltager",
    "Schedar",
    "Sulafat",
    "Umbriel",
    "Vindemiatrix",
    "Zephyr",
    "Zubenelgenubi",
];
const GROK_VOICES: [&str; 5] = ["ara", "eve", "leo", "rex", "sal"];

/// A model that speaks, and the voices it has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Speaking {
    pub model: ListedModel,
    pub voices: Vec<String>,
}

/// What reading a piece took. A provider can charge for one that broke off, too.
#[derive(Debug)]
pub struct Spoken {
    pub end: Result<(), Failure>,
    pub characters: u32,
    /// In dollars, if the provider has a price for characters.
    pub cost: Option<f64>,
    /// What OpenRouter calls it, to ask what it cost.
    pub receipt: Option<String>,
    /// How long it took until there was something to hear.
    pub first_sound: Option<Duration>,
}

/// How far a request came, also when it's given up on.
#[derive(Default)]
struct Progress {
    /// What OpenRouter calls it.
    receipt: Option<String>,
    first_sound: Option<Instant>,
}

/// The voice a model gets unless someone picks another one. Without one of ours, it's the first it lists.
pub fn usual_voice(provider: Provider, model: &str) -> Option<&'static str> {
    match provider {
        Provider::Gemini => Some("Kore"),
        Provider::Xai => Some("eve"),
        Provider::OpenRouter if model.starts_with("google/") => Some("Kore"),
        Provider::OpenRouter if model.starts_with("x-ai/") => Some("eve"),
        _ => None,
    }
}

/// The voices of a model, or nothing if only its owner knows them.
pub async fn voices(provider: Provider, model: &str) -> Vec<String> {
    let known: &[&str] = match provider {
        Provider::Gemini => &GEMINI_VOICES,
        Provider::Xai => &GROK_VOICES,
        Provider::OpenRouter => {
            let listed = openrouter().await.unwrap_or_default();

            if let Some(found) = listed.into_iter().find(|speaking| speaking.model.id == model) {
                return found.voices;
            }

            match usual_voice(provider, model) {
                Some("Kore") => &GEMINI_VOICES,
                Some(_) => &GROK_VOICES,
                None => &[],
            }
        }
        _ => &[],
    };

    known.iter().map(|voice| (*voice).to_owned()).collect()
}

/// Ask OpenRouter which models can speak, and with which voices. It tells anyone, so this needs no key.
///
/// Left out are the free ones, whose makers may train on what they get, the ones that end soon, and the
/// ones that want a recording of someone instead of a voice.
pub async fn openrouter() -> Option<Vec<Speaking>> {
    let answer = get(
        Provider::OpenRouter.label(),
        client::get(format!("{OPENROUTER}/models?output_modalities=speech")),
    )
    .await?;

    let listed = answer["data"].as_array()?.iter().filter_map(|entry| {
        let id = entry["id"].as_str().filter(|id| !id.contains(':') && is_model_id(id))?;
        let speaks = entry["architecture"]["output_modalities"]
            .as_array()?
            .iter()
            .any(|kind| kind == "speech");
        let voices: Vec<String> = entry["supported_voices"]
            .as_array()?
            .iter()
            .filter_map(Value::as_str)
            .filter(|voice| voice.len() <= 100)
            .take(1_000)
            .map(str::to_owned)
            .collect();

        (speaks && !voices.is_empty() && entry["expiration_date"].is_null()).then(|| Speaking {
            model: ListedModel {
                id: id.to_owned(),
                name: entry["name"].as_str().unwrap_or(id).chars().take(200).collect(),
                ..ListedModel::default()
            },
            voices,
        })
    });

    Some(listed.take(500).collect())
}

/// Have a model read this, and pass the sound on as it comes in. It's asked once, and no other provider
/// gets the text instead. `base` is where the provider is. Whoever calls this finishes the sound. It's
/// only an error if the provider read nothing.
pub async fn speak(
    access: &Access,
    base: &str,
    model: &str,
    voice: Option<&str>,
    text: &str,
    sound: &Sound,
) -> Result<Spoken, Failure> {
    let host = elsewhere(access, base);
    let name = host.as_deref().unwrap_or_else(|| access.provider.label());
    let request = access.sign(ask(access.provider, base, model, voice, text));

    let started = Instant::now();
    let mut progress = Progress::default();
    let passed_on = pass_on(name, access.provider, model, request, sound, &mut progress);
    let end = match tokio::time::timeout(TIMEOUT, passed_on).await {
        Ok(Err(failure)) if progress.first_sound.is_none() => return Err(failure),
        Ok(end) => end,
        // Nobody knows how much of it was read by then...
        Err(_) => Err(format!("{name} took too long to read this.").into()),
    };

    let characters = u32::try_from(text.chars().count()).unwrap_or(u32::MAX);

    Ok(Spoken {
        end,
        characters,
        cost: (access.provider == Provider::Xai && host.is_none()).then(|| f64::from(characters) * 15.0 / 1_000_000.0),
        // Only OpenRouter tells...
        receipt: progress.receipt.filter(|_| access.provider == Provider::OpenRouter),
        first_sound: progress.first_sound.map(|first| first.duration_since(started)),
    })
}

/// What OpenRouter charged for something, once it knows.
pub async fn cost(access: &Access, base: &str, receipt: &str) -> Option<f64> {
    let is_plain = receipt
        .chars()
        .all(|character| character.is_ascii_alphanumeric() || "-_".contains(character));

    if !is_plain {
        return None;
    }

    let answer = get(
        access.provider.label(),
        access.sign(client::get(format!("{base}/generation?id={receipt}"))),
    )
    .await?;

    answer["data"]["total_cost"]
        .as_f64()
        .filter(|cost| cost.is_finite() && *cost >= 0.0)
}

fn ask(provider: Provider, base: &str, model: &str, voice: Option<&str>, text: &str) -> PendingRequest {
    match provider {
        Provider::Gemini => client::post(format!("{base}/interactions")).json(json!({
            "store": false,
            "stream": true,
            "model": model,
            "input": [{ "type": "user_input", "content": [{ "type": "text", "text": text }] }],
            "response_format": { "type": "audio" },
            "generation_config": { "speech_config": [{ "voice": voice }] },
        })),
        // It has only one model...
        Provider::Xai => client::post(format!("{base}/tts")).json(json!({
            "text": text,
            "voice_id": voice,
            "language": "auto",
            "output_format": { "codec": "mp3" },
        })),
        _ => {
            let mut body = json!({ "model": model, "input": text, "response_format": format(provider, model) });

            if let Some(voice) = voice {
                body["voice"] = json!(voice);
            }

            // Nobody who trains on it...
            if provider == Provider::OpenRouter {
                body["provider"] = json!({ "data_collection": "deny" });
            }

            client::post(format!("{base}/audio/speech")).json(body)
        }
    }
}

/// These only send samples, and every other one makes MP3.
fn format(provider: Provider, model: &str) -> &'static str {
    let only_samples = ["google/", "heygen/"].iter().any(|maker| model.starts_with(maker));

    if provider == Provider::OpenRouter && only_samples {
        "pcm"
    } else {
        "mp3"
    }
}

async fn pass_on(
    name: &str,
    provider: Provider,
    model: &str,
    request: PendingRequest,
    sound: &Sound,
    progress: &mut Progress,
) -> Result<(), Failure> {
    let response = request
        .timeout(90.seconds())
        // The text would go along to wherever it leads...
        .configure_transport(|transport| transport.redirect(Policy::none()))
        .stream()
        .await
        .map_err(|error| unreachable(name, &error))?;
    let status = response.status().as_u16();
    let content_type = response.header("content-type").unwrap_or_default().to_ascii_lowercase();
    progress.receipt = response.header("x-generation-id").map(str::to_owned);
    let mut chunks = response.chunks();

    if !(200..300).contains(&status) {
        let mut body = Vec::new();

        while let Some(Ok(chunk)) = chunks.next().await {
            body.extend_from_slice(&chunk);

            if body.len() > MAX_REFUSAL_BYTES {
                break;
            }
        }

        return Err(refused(Part::Speak, name, provider, status, &body));
    }

    let mut events = (provider == Provider::Gemini).then(Events::default);
    let kind = if events.is_some() {
        Kind::Samples { rate: RATE }
    } else {
        kind(&content_type, format(provider, model), model).ok_or_else(|| unreadable(name))?
    };
    sound.begin(kind);

    while let Some(chunk) = chunks.next().await {
        let chunk = chunk.map_err(|_| format!("{name} broke off while reading this."))?;
        let chunk = match &mut events {
            Some(events) => events.read(&chunk).ok_or_else(|| unreadable(name))?,
            None => chunk,
        };

        if !chunk.is_empty() {
            progress.first_sound.get_or_insert_with(Instant::now);
            sound.push(chunk);
        }

        if sound.length() > MAX_BYTES {
            return Err(format!("{name} sent back too much.").into());
        }
    }

    if progress.first_sound.is_none() {
        return Err(format!("{name} sent back no sound.").into());
    }

    Ok(())
}

/// What a content type means, or nothing if it isn't sound.
fn kind(content_type: &str, asked: &str, model: &str) -> Option<Kind> {
    let mut parts = content_type.split(';').map(str::trim);
    let usual_rate = if model.starts_with("heygen/") { 44_100 } else { RATE };

    Some(match parts.next().unwrap_or_default() {
        "audio/mpeg" | "audio/mp3" => Kind::Mp3,
        "audio/ogg" | "audio/opus" => Kind::Ogg,
        "audio/flac" => Kind::Flac,
        "audio/aac" => Kind::Aac,
        "audio/wav" | "audio/x-wav" | "audio/wave" => Kind::Wav,
        "audio/pcm" | "audio/l16" => Kind::Samples {
            rate: parts
                .find_map(|part| part.strip_prefix("rate=")?.parse().ok())
                .filter(|rate| (8_000..=192_000).contains(rate))
                .unwrap_or(usual_rate),
        },
        // Some servers don't say...
        "" | "application/octet-stream" if asked == "mp3" => Kind::Mp3,
        "" | "application/octet-stream" => Kind::Samples { rate: usual_rate },
        _ => return None,
    })
}

/// Gemini sends its sound as text, in events with one line each.
#[derive(Default)]
struct Events {
    line: Vec<u8>,
}

impl Events {
    /// The sound in the lines that are complete by now, or nothing if they make no sense.
    fn read(&mut self, chunk: &[u8]) -> Option<Bytes> {
        self.line.extend_from_slice(chunk);

        if self.line.len() > MAX_BYTES * 2 {
            return None;
        }

        let Some(end) = self.line.iter().rposition(|byte| *byte == b'\n') else {
            return Some(Bytes::new());
        };
        let rest = self.line.split_off(end + 1);
        let lines = std::mem::replace(&mut self.line, rest);
        let mut sound = Vec::new();

        for line in lines.split(|byte| *byte == b'\n') {
            let Some(data) = line.trim_ascii().strip_prefix(b"data:") else {
                continue;
            };
            // The last one is only a word...
            let Ok(event) = serde_json::from_slice::<Value>(data) else {
                continue;
            };
            let delta = &event["delta"];

            if event["event_type"] == "step.delta" && delta["type"] == "audio" {
                sound.extend(BASE64.decode(delta["data"].as_str()?).ok()?);
            }
        }

        Some(sound.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_content_type_says_what_it_is() {
        for (content_type, asked, model, wanted) in [
            ("audio/mpeg", "mp3", "x-ai/voice", Some(Kind::Mp3)),
            (
                "audio/pcm;rate=48000",
                "pcm",
                "google/tts",
                Some(Kind::Samples { rate: 48_000 }),
            ),
            ("audio/pcm", "pcm", "google/tts", Some(Kind::Samples { rate: 24_000 })),
            ("audio/pcm", "pcm", "heygen/voice", Some(Kind::Samples { rate: 44_100 })),
            (
                "audio/l16; rate=1; channels=1",
                "pcm",
                "google/tts",
                Some(Kind::Samples { rate: 24_000 }),
            ),
            ("", "mp3", "kokoro", Some(Kind::Mp3)),
            ("application/json", "mp3", "kokoro", None),
            ("text/html", "mp3", "kokoro", None),
        ] {
            assert_eq!(kind(content_type, asked, model), wanted, "{content_type}");
        }
    }

    #[test]
    fn events_can_be_cut_anywhere() {
        let sent = b"event: step.start\ndata: {\"event_type\":\"step.start\"}\n\nevent: step.delta\ndata: {\"event_type\":\"step.delta\",\"delta\":{\"type\":\"audio\",\"data\":\"AQID\"}}\r\n\ndata: {\"event_type\":\"step.delta\",\"delta\":{\"type\":\"audio\",\"data\":\"BA==\"}}\n\ndata: [DONE]\n\n";

        for size in [1, 7, sent.len()] {
            let mut events = Events::default();
            let sound: Vec<u8> = sent
                .chunks(size)
                .flat_map(|chunk| events.read(chunk).expect("sense").to_vec())
                .collect();

            assert_eq!(sound, [1, 2, 3, 4], "{size}");
        }

        let mut events = Events::default();
        let broken = b"data: {\"event_type\":\"step.delta\",\"delta\":{\"type\":\"audio\",\"data\":\"!\"}}\n";
        assert!(events.read(broken).is_none());
    }
}
