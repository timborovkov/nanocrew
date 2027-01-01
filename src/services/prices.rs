//! What models cost, how much they can read, whether they can see pictures and how much they can be told to think,
//! from the public list at <https://models.dev>. Asking for it sends nothing about anyone.

use std::collections::HashMap;
use std::time::Duration;

use laravel::cache;
use laravel::http::client;
use laravel::time::ToSpan;
use serde::{Deserialize, Serialize};

use crate::ai::room::Limits;
use crate::config::services::ModelList;
use crate::models::{Effort, Provider, UsageRecord};

const SOON: Duration = Duration::from_secs(3);
const SAVED: &str = "model-prices-sight-limits-and-effort";
const FAILED: &str = "model-prices-failed";
const SLOW: &str = "model-prices-slow";
const PER: f64 = 1_000_000.0;

/// Prices by provider, and then by model.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Prices {
    costs: HashMap<String, HashMap<String, Price>>,
    /// Whether each one takes pictures.
    sees: HashMap<String, HashMap<String, bool>>,
    limits: HashMap<String, HashMap<String, Limits>>,
    /// How much each one can be told to think, for those that can.
    efforts: HashMap<String, HashMap<String, Vec<Effort>>>,
}

/// As the list has them. What a model can read may be less than all but its answer.
#[derive(Deserialize)]
struct ListedLimits {
    context: u64,
    input: Option<u64>,
    output: Option<u64>,
}

/// In dollars for a million tokens.
#[derive(Clone, Serialize, Deserialize)]
struct Price {
    #[serde(flatten)]
    rates: Rates,
    /// Some models cost more once they've read a lot.
    #[serde(default)]
    tiers: Vec<Tier>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Rates {
    input: f64,
    output: f64,
    cache_read: Option<f64>,
    cache_write: Option<f64>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Tier {
    #[serde(flatten)]
    rates: Rates,
    tier: Above,
}

#[derive(Clone, Serialize, Deserialize)]
struct Above {
    size: u64,
}

#[derive(Deserialize)]
struct Listed {
    #[serde(default)]
    models: HashMap<String, ListedPrice>,
}

#[derive(Deserialize)]
struct ListedPrice {
    /// Kept loose, so one odd entry doesn't lose the whole list.
    #[serde(default)]
    cost: serde_json::Value,
    #[serde(default)]
    modalities: serde_json::Value,
    #[serde(default)]
    limit: serde_json::Value,
    #[serde(default)]
    reasoning_options: serde_json::Value,
}

/// The list if it's there already, for whoever can't wait for it.
pub async fn saved() -> laravel::Result<Option<Prices>> {
    cache::get(SAVED).await
}

/// Today's prices, or nothing while the list can't be reached or is turned off.
pub async fn load() -> laravel::Result<Option<Prices>> {
    if laravel::config().section::<ModelList>().url == "off" {
        return Ok(None);
    }

    if let Some(prices) = cache::get::<Prices>(SAVED).await? {
        return Ok(Some(prices));
    }

    if cache::get::<bool>(FAILED).await?.is_some() {
        return Ok(None);
    }

    match fetch().await {
        Ok(prices) => {
            cache::put(SAVED, &prices, 1.day()).await?;
            Ok(Some(prices))
        }
        Err(error) => {
            tracing::warn!(%error, "couldn't get the list of model prices");
            cache::put(FAILED, &true, 1.hour()).await?;
            Ok(None)
        }
    }
}

/// The same, for a run that's about to begin. When the list is slow, the next ones don't wait for it either, but
/// whatever finds out what an answer cost still does, or a spending limit would come too late.
pub async fn load_soon() -> laravel::Result<Option<Prices>> {
    if cache::get::<bool>(SLOW).await?.is_some() {
        return saved().await;
    }

    if let Ok(prices) = tokio::time::timeout(SOON, load()).await {
        return prices;
    }

    cache::put(SLOW, &true, 10.minutes()).await?;

    Ok(None)
}

async fn fetch() -> laravel::Result<Prices> {
    let response = client::get(&laravel::config().section::<ModelList>().url)
        .total_timeout(30.seconds())
        .await?;

    if !response.successful() {
        return Err(laravel::Error::msg(format!("the list answered {}", response.status())));
    }

    let mut listed: HashMap<String, serde_json::Value> = response.json()?;
    let mut prices = Prices::default();

    for name in ["anthropic", "openai", "google", "xai", "openrouter"] {
        let Some(provider) = listed.remove(name) else {
            continue;
        };
        let provider: Listed = serde_json::from_value(provider)?;
        let sees = provider.models.iter().filter_map(|(id, model)| {
            let takes = model.modalities["input"].as_array()?;

            Some((id.clone(), takes.iter().any(|kind| kind == "image")))
        });
        prices.sees.insert(name.to_owned(), sees.collect());

        let limits = provider
            .models
            .iter()
            .filter_map(|(id, model)| Some((id.clone(), limits(&model.limit)?)));
        prices.limits.insert(name.to_owned(), limits.collect());

        let efforts = provider
            .models
            .iter()
            .map(|(id, model)| (id.clone(), efforts(&model.reasoning_options)))
            .filter(|(_, efforts)| !efforts.is_empty());
        prices.efforts.insert(name.to_owned(), efforts.collect());

        let costs = provider
            .models
            .into_iter()
            .filter_map(|(id, model)| Some((id, serde_json::from_value(model.cost).ok()?)))
            .collect();
        prices.costs.insert(name.to_owned(), costs);
    }

    Ok(prices)
}

/// The ones we know. Models can have more, such as `max`.
fn efforts(listed: &serde_json::Value) -> Vec<Effort> {
    let options = listed.as_array().into_iter().flatten();

    options
        .filter(|option| option["type"] == "effort")
        .filter_map(|option| option["values"].as_array())
        .flatten()
        .filter_map(|value| Effort::deserialize(value).ok())
        .collect()
}

fn limits(listed: &serde_json::Value) -> Option<Limits> {
    let listed = ListedLimits::deserialize(listed).ok()?;
    let answer = listed.output.filter(|output| *output > 0);
    let readable = listed.input.filter(|input| *input > 0);
    let window = match readable {
        Some(input) => listed.context.min(input.saturating_add(answer.unwrap_or_default())),
        None => listed.context,
    };

    // It says 0 for some that nobody knows...
    (window > 0).then_some(Limits {
        window: usize::try_from(window).ok()?,
        answer: answer.and_then(|answer| u32::try_from(answer).ok()),
    })
}

/// Whether the list could have a price for this. Your own server has none.
pub fn may_know(provider: Option<Provider>) -> bool {
    provider.and_then(listed_as).is_some()
}

/// Whether an answer from there adds to what someone spends, as far as anyone can tell. A ChatGPT plan is
/// paid already.
pub fn is_paid(provider: Option<Provider>) -> bool {
    may_know(provider) && provider != Some(Provider::ChatGpt)
}

/// What an answer cost in dollars, from the ones that say so with it. That's what they charge, while the list only
/// knows the usual price of a model that several companies may run, at a price of their own:
///
/// - <https://openrouter.ai/docs/cookbook/administration/usage-accounting>
/// - <https://docs.grok.com/developers/cost-tracking>
pub fn told(provider: Option<Provider>, usage: &serde_json::Value) -> Option<f64> {
    /// How many of its ticks xAI counts in a dollar.
    const TICKS: f64 = 10_000_000_000.0;

    let cost = match provider? {
        // With someone's own key at the company that answers, that one charges too...
        Provider::OpenRouter if usage["is_byok"] == true => {
            usage["cost"].as_f64()? + usage["cost_details"]["upstream_inference_cost"].as_f64()?
        }
        Provider::OpenRouter => usage["cost"].as_f64()?,
        Provider::Xai => usage["cost_in_usd_ticks"].as_f64()? / TICKS,
        _ => return None,
    };

    (cost.is_finite() && cost >= 0.0).then_some(cost)
}

fn listed_as(provider: Provider) -> Option<&'static str> {
    match provider {
        Provider::Anthropic => Some("anthropic"),
        // What the same work would cost with a key...
        Provider::OpenAi | Provider::ChatGpt => Some("openai"),
        Provider::Gemini => Some("google"),
        Provider::Xai => Some("xai"),
        Provider::OpenRouter => Some("openrouter"),
        Provider::Compatible => None,
    }
}

impl Prices {
    /// The name the list has for a model, if it's on it. Any other name may be someone's own.
    pub fn listed(&self, provider: Provider, model: &str) -> Option<&str> {
        let provider = listed_as(provider)?;
        let find = |name: &str| {
            let seen = self.sees.get(provider).and_then(|models| models.get_key_value(name));
            let priced = self.costs.get(provider).and_then(|models| models.get_key_value(name));

            seen.map(|(name, _)| name).or(priced.map(|(name, _)| name))
        };

        find(model).or_else(|| find(plain_name(model))).map(String::as_str)
    }

    /// Whether a model takes pictures, if the list says so.
    pub fn sees(&self, provider: Provider, model: &str) -> Option<bool> {
        let models = self.sees.get(listed_as(provider)?)?;

        [model, plain_name(model)]
            .into_iter()
            .find_map(|name| models.get(name))
            .copied()
    }

    /// How much a model can read and write, if the list says so.
    pub fn limits(&self, provider: Provider, model: &str) -> Option<Limits> {
        let models = self.limits.get(listed_as(provider)?)?;

        [model, plain_name(model)]
            .into_iter()
            .find_map(|name| models.get(name))
            .copied()
    }

    /// How much a model can be told to think. Empty if it can't, or if the list doesn't say.
    pub fn efforts(&self, provider: Provider, model: &str) -> Vec<Effort> {
        let models = listed_as(provider).and_then(|provider| self.efforts.get(provider));

        [model, plain_name(model)]
            .into_iter()
            .find_map(|name| models?.get(name))
            .cloned()
            .unwrap_or_default()
    }

    /// What an answer costs, in dollars.
    pub fn cost(&self, record: &UsageRecord) -> Option<f64> {
        let models = self.costs.get(listed_as(record.provider?)?)?;
        let price = models.get(&record.asked_model).or_else(|| {
            // It costs something else then, and nobody says what...
            if has_own_price(&record.asked_model) || has_own_price(&record.model) {
                return models.get(&record.model).filter(|_| has_own_price(&record.model));
            }

            [
                &record.model,
                plain_name(&record.model),
                plain_name(&record.asked_model),
            ]
            .into_iter()
            .find_map(|name| models.get(name))
        })?;
        let rates = price
            .tiers
            .iter()
            .filter(|tier| record.input_tokens > tier.tier.size)
            .max_by_key(|tier| tier.tier.size)
            .map_or(&price.rates, |tier| &tier.rates);

        let fresh = record
            .input_tokens
            .saturating_sub(record.cached_tokens)
            .saturating_sub(record.cache_write_tokens);
        let parts = [
            (fresh, rates.input),
            (record.cached_tokens, rates.cache_read.unwrap_or(rates.input)),
            (record.cache_write_tokens, rates.cache_write.unwrap_or(rates.input)),
            (record.output_tokens, rates.output),
        ];

        #[expect(clippy::cast_precision_loss, reason = "nobody uses that many tokens")]
        let cost = parts.iter().map(|(tokens, rate)| *tokens as f64 * rate / PER).sum();

        Some(cost)
    }
}

/// How OpenRouter should route a request, which leaves the price about the same.
const ROUTES: [&str; 3] = ["nitro", "floor", "exacto"];

/// Whether this is a variant with a price of its own, such as `:free` or `:batch`.
fn has_own_price(model: &str) -> bool {
    model
        .split_once(':')
        .is_some_and(|(_, variant)| !ROUTES.contains(&variant))
}

/// A model's name without its route or its date, such as `-20260101` or `-2026-01-01`.
fn plain_name(model: &str) -> &str {
    let model = model.split_once(':').map_or(model, |(name, _)| name);
    let is_date = |date: &str| {
        date.bytes().filter(u8::is_ascii_digit).count() == 8
            && match date.len() {
                8 => true,
                10 => date.as_bytes()[4] == b'-' && date.as_bytes()[7] == b'-',
                _ => false,
            }
    };

    [8, 10]
        .into_iter()
        .filter_map(|length| model.split_at_checked(model.len().checked_sub(length + 1)?))
        .find(|(_, end)| end.strip_prefix('-').is_some_and(is_date))
        .map_or(model, |(name, _)| name)
}

#[cfg(test)]
mod tests {
    use super::{has_own_price, plain_name};

    #[test]
    fn a_date_or_route_is_not_part_of_the_name() {
        assert_eq!(plain_name("claude-x-4-5-20251001"), "claude-x-4-5");
        assert_eq!(plain_name("gpt-6-2026-10-01"), "gpt-6");
        assert_eq!(plain_name("maker/model:nitro"), "maker/model");
        assert_eq!(plain_name("gpt-6"), "gpt-6");
        assert_eq!(plain_name("x"), "x");
    }

    #[test]
    fn some_variants_have_a_price_of_their_own() {
        assert!(has_own_price("maker/model:batch") && has_own_price("maker/model:free"));
        assert!(!has_own_price("maker/model:nitro") && !has_own_price("maker/model"));
    }
}
