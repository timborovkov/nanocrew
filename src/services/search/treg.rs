use laravel::http::client;
use serde_json::{Value, json};

use super::{Found, Lookup, RESULTS, ServicePage, ask, found, unreadable};

const NAME: &str = "Treg";
const ADDRESS: &str = "https://treg.to/call";

/// The most one request may cost, in dollars. Most take a tenth of a cent, and its own limit is $1.
const MAX_COST: &str = "0.01";

/// Search with Treg, which hands the words on to one of many services.
pub async fn search(key: &str, query: &str) -> Result<Lookup<Vec<Found>>, String> {
    let (answer, cost) = send(key, "treg.web.search", json!({ "q": query, "limit": RESULTS })).await?;
    // Each of those has names of its own for the same things...
    let results = found(NAME, &answer["output"]["results"], |result| {
        Found::new(
            &first(result, &["title", "name"]).unwrap_or_default(),
            &first(result, &["url", "link", "href"])?,
            &first(
                result,
                &[
                    "snippet",
                    "description",
                    "text",
                    "content",
                    "excerpts",
                    "snippets",
                    "highlights",
                    "summary",
                ],
            )
            .unwrap_or_default(),
            first(result, &["published_date", "publishedDate", "published_at", "date"]).as_deref(),
        )
    })?;

    Ok(Lookup { found: results, cost })
}

pub async fn read(key: &str, address: &str) -> Result<Lookup<ServicePage>, String> {
    let (answer, cost) = send(key, "treg.web.extract", json!({ "url": address })).await?;
    let pages = answer["output"]["pages"].as_array().ok_or_else(|| unreadable(NAME))?;
    let page = pages
        .first()
        .ok_or_else(|| format!("{NAME} couldn't get the page either."))?;
    let text = ["markdown", "content", "text", "raw_content", "full_content", "excerpts"];

    Ok(Lookup {
        found: ServicePage {
            address: first(page, &["url", "link"]),
            title: first(page, &["title"])
                .or_else(|| first(&page["metadata"], &["title"]))
                .unwrap_or_default(),
            text: first(page, &text).ok_or_else(|| unreadable(NAME))?,
        },
        cost,
    })
}

/// Call one of its tools, and say what that cost. Nothing but searching and reading goes through here.
async fn send(key: &str, tool: &str, body: Value) -> Result<(Value, Option<String>), String> {
    let request = client::post(format!("{ADDRESS}/{tool}"))
        .header("x-treg-token", key)
        .header("x-treg-route-max-cost", MAX_COST)
        // If something on the way sends it twice, it still only costs once...
        .header("idempotency-key", laravel::str::random(32))
        .json(body);
    let answer = ask(NAME, request).await?;

    // It says so when a search would cost more than we let it...
    if answer.status == 402 && answer.body.to_string().contains("route_max_cost") {
        return Err(format!(
            "This would cost more than ${MAX_COST} at {NAME}, so it wasn't done."
        ));
    }

    let cost = answer.headers.get("x-treg-cost-micro");
    let cost = cost.and_then(|cost| cost.to_str().ok()?.parse().ok()).and_then(dollars);

    Ok((answer.paid()?, cost))
}

/// From millionths of a dollar, without zeros nobody needs.
fn dollars(millionths: u64) -> Option<String> {
    let amount = format!("{}.{:06}", millionths / 1_000_000, millionths % 1_000_000);
    let short = amount.trim_end_matches('0');

    (millionths > 0).then(|| format!("${short:0<4}"))
}

/// The first of these that has text in it, on its own or in a list.
fn first(value: &Value, names: &[&str]) -> Option<String> {
    names.iter().find_map(|name| {
        let text = match &value[*name] {
            Value::String(text) => text.clone(),
            Value::Array(parts) => parts.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("\n"),
            _ => return None,
        };

        (!text.trim().is_empty()).then_some(text)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_price_is_short() {
        for (millionths, price) in [
            (0, None),
            (890, Some("$0.00089")),
            (10_000, Some("$0.01")),
            (100_000, Some("$0.10")),
            (1_000_000, Some("$1.00")),
        ] {
            assert_eq!(dollars(millionths).as_deref(), price);
        }
    }
}
