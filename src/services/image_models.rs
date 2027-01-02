//! Models that make pictures. Each provider has its own way to ask one, and to say what it cost.

use std::error::Error;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use futures_util::StreamExt;
use laravel::ai;
use laravel::http::client::reqwest;
use laravel::http::client::reqwest::redirect::Policy;
use laravel::http::client::{self, PendingRequest};
use laravel::prelude::*;
use laravel::time::ToSpan;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::voice::{get, unreachable};
use crate::models::{ListedModel, Provider};
use crate::services::providers::{Access, KeyTrouble, OPENROUTER, blames_the_key, is_model_id, key_trouble};

/// Good ones can take minutes.
const TIMEOUT: Duration = Duration::from_secs(4 * 60);
/// How long someone who just connected a provider waits for its list.
const LOOK_FOR: Duration = Duration::from_secs(10);
/// A picture of 10 MB, as text.
const MAX_ANSWER_BYTES: usize = 16 * 1024 * 1024;

/// The models of providers that don't say what a picture cost, only how much went in and out. So only those
/// with a known price are here, or a spending limit couldn't count them. Checked on their own pages on
/// 27 December 2026, where none of them had an end date.
const PRICED: [(Provider, &str, &str); 4] = [
    (Provider::OpenAi, "gpt-image-2.6-sunburst", "GPT Image 2.6 Sunburst"),
    (Provider::OpenAi, "gpt-image-2.6-flare", "GPT Image 2.6 Flare"),
    (Provider::Gemini, "gemini-nano-banana-3", "Nano Banana 3"),
    (Provider::Gemini, "gemini-nano-banana-2.1", "Nano Banana 2.1"),
];

/// xAI says what each picture cost, so any other of its models can be typed.
const XAI: [(&str, &str); 2] = [
    ("grok-imagine-image-2.0", "Grok Imagine Image 2.0"),
    ("grok-imagine-image", "Grok Imagine Image"),
];

/// What Codex makes pictures with on a ChatGPT plan. Nobody can choose another one there.
const ON_PLAN: (&str, &str) = ("gpt-image-2", "GPT Image 2");

/// Dollars for each token, the same for all of OpenAI's models above.
const OPENAI_TEXT: f64 = 5.0 / 1_000_000.0;
const OPENAI_PICTURE: f64 = 8.0 / 1_000_000.0;
const OPENAI_MADE: f64 = 30.0 / 1_000_000.0;

/// The same for Google's, which charge for a picture of the size we ask for as a whole.
const GEMINI_READ: f64 = 1.5 / 1_000_000.0;
const GEMINI_THOUGHT: f64 = 7.5 / 1_000_000.0;
const GEMINI_PICTURE: f64 = 0.0336;

/// How many of its ticks are a dollar.
const XAI_TICKS: f64 = 10_000_000_000.0;

/// What a picture is like. Nearly every model can make these.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum, ai::Schema)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    Square,
    /// 16:9.
    Wide,
    /// 9:16.
    Tall,
}

impl Shape {
    fn ratio(self) -> &'static str {
        match self {
            Self::Square => "1:1",
            Self::Wide => "16:9",
            Self::Tall => "9:16",
        }
    }

    /// The same for OpenAI, which wants pixels.
    fn size(self) -> &'static str {
        match self {
            Self::Square => "1024x1024",
            Self::Wide => "1536x864",
            Self::Tall => "864x1536",
        }
    }
}

/// A picture to change.
pub struct Original {
    pub bytes: Vec<u8>,
    pub media_type: &'static str,
}

pub struct Wanted<'a> {
    pub prompt: &'a str,
    pub shape: Option<Shape>,
    pub original: Option<&'a Original>,
}

/// What a provider did. It can charge for something that's no use to anyone.
#[derive(Debug)]
pub struct Answer {
    pub picture: Result<Vec<u8>, String>,
    /// Whether it may have charged for it.
    pub charged: bool,
    /// In dollars, if it's known.
    pub cost: Option<f64>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub key_trouble: KeyTrouble,
}

impl Answer {
    pub fn nothing(reason: String, charged: bool) -> Self {
        Self {
            picture: Err(reason),
            charged,
            cost: None,
            input_tokens: 0,
            output_tokens: 0,
            key_trouble: KeyTrouble::None,
        }
    }
}

pub fn can(provider: Provider) -> bool {
    match provider {
        Provider::OpenAi
        | Provider::ChatGpt
        | Provider::OpenRouter
        | Provider::Gemini
        | Provider::Xai
        | Provider::Compatible => true,
        Provider::Anthropic => false,
    }
}

/// Whether what this model's pictures cost can be told, as far as its provider charges for them.
pub fn has_price(provider: Provider, model: &str) -> bool {
    match provider {
        Provider::OpenAi | Provider::Gemini => PRICED.iter().any(|(its, id, _)| *its == provider && *id == model),
        Provider::ChatGpt => model == ON_PLAN.0,
        _ => true,
    }
}

/// Whether a provider has a model to begin with. Someone's own server has none, because nobody knows what it can do or
/// what that costs.
pub fn has_usual(provider: Provider) -> bool {
    can(provider) && provider != Provider::Compatible
}

/// The model to begin with at a provider: a quick one that costs a few cents at most for a usual picture.
pub async fn usual(provider: Provider) -> Option<String> {
    let id = match provider {
        Provider::OpenAi => "gpt-image-2.6-flare",
        Provider::ChatGpt => ON_PLAN.0,
        Provider::Gemini => "gemini-nano-banana-3",
        Provider::Xai => "grok-imagine-image-2.0",
        Provider::OpenRouter => {
            let id = "google/gemini-nano-banana-3";
            // Its list changes often...
            let listed = tokio::time::timeout(LOOK_FOR, openrouter()).await.ok()??;

            return listed.into_iter().map(|model| model.id).find(|listed| listed == id);
        }
        Provider::Anthropic | Provider::Compatible => return None,
    };

    Some(id.to_owned())
}

/// The models of a provider that we know by name.
pub fn known(provider: Provider) -> Vec<ListedModel> {
    let listed = |id: &str, name: &str| ListedModel {
        id: id.to_owned(),
        name: name.to_owned(),
        ..ListedModel::default()
    };

    match provider {
        Provider::Xai => XAI.iter().map(|(id, name)| listed(id, name)).collect(),
        Provider::ChatGpt => vec![listed(ON_PLAN.0, ON_PLAN.1)],
        _ => PRICED
            .iter()
            .filter(|(its, ..)| *its == provider)
            .map(|(_, id, name)| listed(id, name))
            .collect(),
    }
}

/// Whether a model on someone's own server is named like one that makes pictures.
pub fn suits(id: &str) -> bool {
    let id = id.to_ascii_lowercase();

    ["image", "flux", "diffusion", "sdxl", "sd3", "dall-e"]
        .iter()
        .any(|part| id.contains(part))
}

/// Ask OpenRouter which models make pictures. It tells anyone, so this needs no key.
///
/// Left out are the ones that need a picture to start from, and the ones that only draw SVG, which we don't
/// keep.
pub async fn openrouter() -> Option<Vec<ListedModel>> {
    let answer = get(
        Provider::OpenRouter.label(),
        client::get(format!("{OPENROUTER}/images/models")),
    )
    .await?;

    let listed = answer["data"].as_array()?.iter().filter_map(|entry| {
        let id = entry["id"].as_str().filter(|id| !id.contains(':') && is_model_id(id))?;
        let settings = &entry["supported_parameters"];
        let reads = entry["architecture"]["input_modalities"]
            .as_array()?
            .iter()
            .any(|kind| kind == "text");
        let needs_picture = settings["input_references"]["min"].as_u64().unwrap_or(0) > 0;
        let only_draws = settings["output_format"]["values"]
            .as_array()
            .is_some_and(|formats| !formats.is_empty() && formats.iter().all(|format| format == "svg"));

        (reads && !needs_picture && !only_draws).then(|| ListedModel {
            id: id.to_owned(),
            name: entry["name"].as_str().unwrap_or(id).chars().take(200).collect(),
            ..ListedModel::default()
        })
    });

    Some(listed.take(500).collect())
}

/// Have a model make a picture. It's asked once, and nobody else gets the words instead.
pub async fn make(access: &Access, model: &str, wanted: &Wanted<'_>) -> Answer {
    let name = access.provider.label();
    let asked = send(name, access.sign(ask(access, model, wanted)));

    let (status, body) = match tokio::time::timeout(TIMEOUT, asked).await {
        Ok(Ok(answer)) => answer,
        Ok(Err(nothing)) => return nothing,
        Err(_) => return too_slow(name),
    };

    if status == 408 {
        return too_slow(name);
    }

    if !(200..300).contains(&status) {
        // One that broke down may have got as far as charging for it...
        return Answer {
            key_trouble: key_trouble(access.provider, status, &String::from_utf8_lossy(&body)),
            ..Answer::nothing(refused(name, access.provider, status, &body), status >= 500)
        };
    }

    let Ok(body) = serde_json::from_slice::<Value>(&body) else {
        return Answer::nothing(format!("{name} sent back something unexpected."), true);
    };

    read(access.provider, &body)
}

fn too_slow(name: &str) -> Answer {
    Answer::nothing(format!("{name} took too long to make this."), true)
}

fn ask(access: &Access, model: &str, wanted: &Wanted<'_>) -> PendingRequest {
    let base = access.base();
    let Wanted {
        prompt,
        shape,
        original,
    } = wanted;
    let data = original.map(|original| BASE64.encode(&original.bytes));
    let address = original
        .zip(data.as_ref())
        .map(|(original, data)| format!("data:{};base64,{data}", original.media_type));

    match access.provider {
        Provider::OpenRouter => {
            let mut body = json!({
                "model": model,
                "prompt": prompt,
                // Nobody who trains on it...
                "provider": { "data_collection": "deny" },
            });

            if let Some(shape) = shape {
                body["aspect_ratio"] = json!(shape.ratio());
            }

            if let Some(address) = address {
                body["input_references"] = json!([{ "type": "image_url", "image_url": { "url": address } }]);
            }

            client::post(format!("{base}/images")).json(body)
        }
        Provider::Gemini => {
            let mut input = vec![json!({ "type": "text", "text": prompt })];
            // The price goes by the size...
            let mut format = json!({ "type": "image", "image_size": "1K" });

            if let Some((original, data)) = original.zip(data) {
                input.push(json!({ "type": "image", "mime_type": original.media_type, "data": data }));
            }

            if let Some(shape) = shape {
                format["aspect_ratio"] = json!(shape.ratio());
            }

            client::post(format!("{base}/interactions")).json(json!({
                "store": false,
                "model": model,
                "input": input,
                "response_format": format,
            }))
        }
        Provider::Xai => {
            let mut body = json!({ "model": model, "prompt": prompt, "response_format": "b64_json" });

            if let Some(shape) = shape {
                body["aspect_ratio"] = json!(shape.ratio());
            }

            match address {
                Some(address) => {
                    body["image"] = json!({ "url": address, "type": "image_url" });
                    client::post(format!("{base}/images/edits")).json(body)
                }
                None => client::post(format!("{base}/images/generations")).json(body),
            }
        }
        // And whatever works like it...
        _ => {
            let mut body = json!({ "model": model, "prompt": prompt });

            if access.provider == Provider::OpenAi {
                // Left to itself, it can choose one that costs several times as much...
                body["quality"] = json!("medium");
            } else {
                // Others would send an address, which could lead anywhere...
                body["response_format"] = json!("b64_json");
            }

            if let Some(shape) = shape {
                body["size"] = json!(shape.size());
            }

            match address {
                Some(address) => {
                    body["images"] = json!([{ "image_url": address }]);
                    client::post(format!("{base}/images/edits")).json(body)
                }
                None => client::post(format!("{base}/images/generations")).json(body),
            }
        }
    }
}

fn read(provider: Provider, body: &Value) -> Answer {
    let usage = &body["usage"];
    let tokens = |names: &[&str]| names.iter().find_map(|name| usage[*name].as_u64()).unwrap_or(0);
    let found = match provider {
        Provider::Gemini => body["steps"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|step| step["type"] == "model_output")
            .filter_map(|step| step["content"].as_array())
            .flatten()
            .filter(|part| part["type"] == "image")
            .filter_map(|part| part["data"].as_str())
            .next_back(),
        _ => body["data"][0]["b64_json"].as_str(),
    };
    let picture = found
        .and_then(|data| BASE64.decode(data).ok())
        .filter(|bytes| !bytes.is_empty());
    let cost = match provider {
        Provider::OpenRouter => usage["cost"].as_f64(),
        Provider::Xai => usage["cost_in_usd_ticks"].as_f64().map(|ticks| ticks / XAI_TICKS),
        Provider::OpenAi => openai_cost(usage),
        Provider::Gemini => {
            let made = if picture.is_some() { GEMINI_PICTURE } else { 0.0 };

            Some(
                made + count(&usage["total_input_tokens"]) * GEMINI_READ
                    + count(&usage["total_thought_tokens"]) * GEMINI_THOUGHT,
            )
        }
        _ => None,
    };

    Answer {
        picture: picture.ok_or_else(|| {
            format!(
                "{} sent back no picture. It may not want to make this one.",
                provider.label()
            )
        }),
        charged: true,
        cost: cost.filter(|cost| cost.is_finite() && *cost >= 0.0),
        input_tokens: tokens(&["input_tokens", "prompt_tokens", "total_input_tokens"]),
        output_tokens: tokens(&["output_tokens", "completion_tokens", "total_output_tokens"]),
        key_trouble: KeyTrouble::None,
    }
}

/// Whatever it doesn't break down counts as the kind that costs more.
fn openai_cost(usage: &Value) -> Option<f64> {
    let made = usage["output_tokens"].as_f64()?;
    let read = count(&usage["input_tokens"]);
    let text = count(&usage["input_tokens_details"]["text_tokens"]).min(read);

    Some(text * OPENAI_TEXT + (read - text) * OPENAI_PICTURE + made * OPENAI_MADE)
}

fn count(tokens: &Value) -> f64 {
    tokens.as_f64().unwrap_or_default()
}

/// Ask, and get the status with what came back.
async fn send(name: &str, request: PendingRequest) -> Result<(u16, Vec<u8>), Answer> {
    let response = request
        .header("accept", "application/json")
        .timeout(5.minutes())
        // The words would go along to wherever it leads...
        .configure_transport(|transport| transport.redirect(Policy::none()))
        .stream()
        .await
        // Once connected, it may have heard all of it...
        .map_err(|error| Answer::nothing(unreachable(name, &error), !never_connected(&error)))?;
    let status = response.status().as_u16();
    let mut chunks = response.chunks();
    let mut body = Vec::new();

    while let Some(chunk) = chunks.next().await {
        let chunk = chunk.map_err(|_| Answer::nothing(format!("{name} broke off its answer."), true))?;
        body.extend_from_slice(&chunk);

        if body.len() > MAX_ANSWER_BYTES {
            return Err(Answer::nothing(format!("{name} sent back too much."), true));
        }
    }

    Ok((status, body))
}

/// Whether nothing can have been sent.
fn never_connected(error: &client::Error) -> bool {
    error
        .source()
        .and_then(|source| source.downcast_ref::<reqwest::Error>())
        .is_some_and(reqwest::Error::is_connect)
}

/// The provider's own words stay out of it, because they can hold the key or what was asked for.
fn refused(name: &str, provider: Provider, status: u16, body: &[u8]) -> String {
    match status {
        401 => format!("{name} didn't accept the key. Your owner can check it in Settings, under Models."),
        400 | 403 if blames_the_key(&String::from_utf8_lossy(body)) => {
            format!("{name} didn't accept the key. Your owner can check it in Settings, under Models.")
        }
        402 => format!("There's no credit left at {name}."),
        404 if provider == Provider::OpenRouter => {
            "OpenRouter doesn't have this model, or only from someone who may train on what they get. Your owner can \
             pick another one in Settings, under Models."
                .to_owned()
        }
        404 => format!("{name} doesn't have this model. Your owner can pick another one in Settings, under Models."),
        413 => format!("That's too much for {name}."),
        429 => format!("{name} is limiting how much it can be used."),
        300..=499 => format!(
            "{name} turned this down. It may not want to make this picture, or the model can't do what you asked for."
        ),
        _ => format!("{name} is having trouble."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cost(provider: Provider, usage: &Value) -> Option<f64> {
        read(provider, &json!({ "data": [{ "b64_json": "AQID" }], "usage": usage })).cost
    }

    #[test]
    fn what_a_picture_cost_comes_from_what_its_provider_says() {
        assert_eq!(cost(Provider::OpenRouter, &json!({ "cost": 0.04 })), Some(0.04));
        assert_eq!(
            cost(Provider::Xai, &json!({ "cost_in_usd_ticks": 200_000_000 })),
            Some(0.02)
        );
        assert_eq!(cost(Provider::Compatible, &json!({ "cost": 0.04 })), None);

        for (usage, wanted) in [
            (
                json!({ "input_tokens": 1_000_000, "output_tokens": 0, "input_tokens_details": { "text_tokens": 1_000_000 } }),
                5.0,
            ),
            (json!({ "input_tokens": 1_000_000, "output_tokens": 1_000_000 }), 38.0),
        ] {
            let cost = cost(Provider::OpenAi, &usage).expect("a cost");
            assert!((cost - wanted).abs() < 1e-9, "{cost} for {usage}");
        }

        // Nothing it says counts as free...
        assert_eq!(cost(Provider::OpenAi, &json!({})), None);
        assert_eq!(cost(Provider::OpenRouter, &json!({ "cost": -1.0 })), None);
    }

    #[test]
    fn gemini_charges_for_the_picture_as_a_whole() {
        let answer = read(
            Provider::Gemini,
            &json!({
                "steps": [
                    { "type": "thought", "content": [{ "type": "image", "data": "BBBB" }] },
                    { "type": "model_output", "content": [{ "type": "text", "text": "Here." }, { "type": "image", "data": "AQID" }] },
                ],
                "usage": { "total_input_tokens": 1_000, "total_thought_tokens": 0 },
            }),
        );

        assert_eq!(answer.picture.expect("a picture"), [1, 2, 3]);
        assert!((answer.cost.expect("a cost") - 0.0351).abs() < 1e-9);
    }

    #[test]
    fn only_models_with_a_known_cost_count() {
        assert!(has_price(Provider::OpenRouter, "any/model"));
        assert!(has_price(Provider::Gemini, "gemini-nano-banana-3"));
        assert!(!has_price(Provider::Gemini, "gpt-image-2.6-flare"));
        assert!(!has_price(Provider::OpenAi, "gpt-image-9"));
        assert!(has_price(Provider::ChatGpt, "gpt-image-2"));
        assert!(!has_price(Provider::ChatGpt, "gpt-image-2.6-flare"));
    }
}
