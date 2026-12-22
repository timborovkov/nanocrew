//! What models cost, from the public list at <https://models.dev>. Asking for it sends nothing
//! about anyone.

use std::collections::HashMap;

use laravel::cache;
use laravel::http::client;
use laravel::time::ToSpan;
use serde::{Deserialize, Serialize};

use crate::models::{Provider, UsageRecord};

const LIST: &str = "https://models.dev/api.json";
const SAVED: &str = "model-prices";
const FAILED: &str = "model-prices-failed";
const PER: f64 = 1_000_000.0;

/// Prices by provider, and then by model.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Prices(HashMap<String, HashMap<String, Price>>);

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
}

/// Today's prices, or nothing while the list can't be reached.
pub async fn load() -> laravel::Result<Option<Prices>> {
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

async fn fetch() -> laravel::Result<Prices> {
    let response = client::get(LIST).total_timeout(30.seconds()).await?;

    if !response.successful() {
        return Err(laravel::Error::msg(format!("the list answered {}", response.status())));
    }

    let mut listed: HashMap<String, serde_json::Value> = response.json()?;
    let mut prices = HashMap::new();

    for name in ["anthropic", "openai", "google", "xai", "openrouter"] {
        let Some(provider) = listed.remove(name) else {
            continue;
        };
        let provider: Listed = serde_json::from_value(provider)?;
        let models = provider
            .models
            .into_iter()
            .filter_map(|(id, model)| Some((id, serde_json::from_value(model.cost).ok()?)))
            .collect();

        prices.insert(name.to_owned(), models);
    }

    Ok(Prices(prices))
}

/// Whether the list could have a price for this. Your own server has none.
pub fn may_know(provider: Option<Provider>) -> bool {
    provider.and_then(listed_as).is_some()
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
    /// What an answer costs, in dollars.
    pub fn cost(&self, record: &UsageRecord) -> Option<f64> {
        let models = self.0.get(listed_as(record.provider?)?)?;
        let price = models
            .get(&record.model)
            .or_else(|| models.get(plain_name(&record.model)))?;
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

/// A model's name without its date, such as `-20260101`, or how OpenRouter should route it, such as
/// `:nitro`. Free ones keep theirs, because they'd get the price of the paid one.
fn plain_name(model: &str) -> &str {
    let model = match model.split_once(':') {
        Some((name, routing)) if routing != "free" => name,
        _ => model,
    };

    match model.rsplit_once('-') {
        Some((name, date)) if date.len() == 8 && date.bytes().all(|byte| byte.is_ascii_digit()) => name,
        _ => model,
    }
}

#[cfg(test)]
mod tests {
    use super::plain_name;

    #[test]
    fn a_date_or_route_is_not_part_of_the_name() {
        assert_eq!(plain_name("claude-x-4-5-20251001"), "claude-x-4-5");
        assert_eq!(plain_name("maker/model:nitro"), "maker/model");
        assert_eq!(plain_name("maker/model:free"), "maker/model:free");
        assert_eq!(plain_name("gpt-6"), "gpt-6");
    }
}
