use laravel::http::client;
use laravel::http::client::reqwest::Url;
use serde_json::Value;

use super::{Charge, Found, ask, found, unreadable};
use crate::services::addresses::Address;

const NAME: &str = "SearXNG";

const NO_JSON: &str = "SearXNG refused, because it may not answer in JSON yet. Add json to the formats under search in \
    its settings.yml, and restart it.";
const INCOMPLETE: &str = "SearXNG found nothing, but not all of the search engines it asks answered. So this doesn't say \
    that there's nothing.";

/// Search with someone's own SearXNG.
pub async fn search(server: &Address, query: &str) -> Result<Vec<Found>, String> {
    let answer = answer(server, query, None).await?;
    let results = results(&answer)?;

    if results.is_empty() && silent(&answer).is_some() {
        return Err(INCOMPLETE.to_owned());
    }

    Ok(results)
}

/// Search with only one of its search engines. Nothing if that one didn't answer.
pub async fn search_engine(server: &Address, query: &str, engine: &str) -> Result<Option<Vec<Found>>, String> {
    let answer = answer(server, query, Some(engine)).await?;
    let results = results(&answer)?;

    match silent(&answer) {
        Some(reason) if results.is_empty() => {
            tracing::warn!(engine, reason, "a search engine didn't answer the built-in search");

            Ok(None)
        }
        _ => Ok(Some(results)),
    }
}

fn results(answer: &Value) -> Result<Vec<Found>, String> {
    found(NAME, &answer["results"], |result| {
        let text = |name: &str| result[name].as_str().unwrap_or_default();

        Found::new(
            text("title"),
            text("url"),
            text("content"),
            result["publishedDate"].as_str(),
        )
    })
}

/// Why the first search engine that didn't answer didn't, in SearXNG's own words.
fn silent(answer: &Value) -> Option<&str> {
    let engine = answer["unresponsive_engines"].as_array()?.first()?;

    Some(engine[1].as_str().unwrap_or("unknown"))
}

/// Whether it's there and can be searched, whatever it finds.
pub async fn check(server: &Address) -> Result<(), String> {
    let answer = answer(server, "test", None).await?;

    answer["results"]
        .is_array()
        .then_some(())
        .ok_or_else(|| unreadable(NAME))
}

/// A proxy for the internet can't reach what runs beside Nanocrew.
fn is_here(server: &Address) -> bool {
    server.url.starts_with("http://127.0.0.1:")
}

async fn answer(server: &Address, query: &str, engine: Option<&str>) -> Result<Value, String> {
    let address = format!("{}/search", server.url);
    let engine = engine.map(|engine| ("engines", engine));
    let address = Url::parse_with_params(&address, [("q", query), ("format", "json")].into_iter().chain(engine))
        .map_err(|_| "The address of SearXNG isn't valid.".to_owned())?;
    let is_here = is_here(server);
    let (name, value) = server.guard();
    let answer = ask(
        NAME,
        Charge::Free,
        client::get(address.as_str())
            .redact_url()
            .header(name, value)
            .configure_transport(move |transport| if is_here { transport.no_proxy() } else { transport }),
    )
    .await?;

    if answer.status == 403 {
        return Err(NO_JSON.to_owned());
    }

    answer.accepted()
}
