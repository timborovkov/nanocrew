use laravel::http::client;
use serde_json::{Value, json};

use super::{
    Charge, Found, Lookup, MAX_COST, RESULTS, ServicePage, ask, dollars, first, found, too_expensive, unreadable,
};

const NAME: &str = "Treg";
const ADDRESS: &str = "https://treg.to/call";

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
        // Its own limit is $1...
        .header("x-treg-route-max-cost", MAX_COST.to_string())
        // If something on the way sends it twice, it still only costs once...
        .header("idempotency-key", laravel::str::random(32))
        .json(body);
    let answer = ask(NAME, Charge::Paid, request).await?;

    // It says so when a search would cost more than we let it...
    if answer.status == 402 && answer.body.to_string().contains("route_max_cost") {
        return Err(too_expensive(NAME));
    }

    let cost = answer.headers.get("x-treg-cost-micro");
    let cost = cost.and_then(|cost| cost.to_str().ok()?.parse().ok()).and_then(dollars);

    Ok((answer.paid()?, cost))
}
