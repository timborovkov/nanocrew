use laravel::http::client;
use laravel::http::client::reqwest::Url;
use serde_json::Value;

use super::{Charge, Found, ask, found, unreadable};
use crate::services::addresses::Address;

const NAME: &str = "SearXNG";

const NO_JSON: &str = "SearXNG refused, because it may not answer in JSON yet. Add json to the formats under search in \
    its settings.yml, and restart it.";
const NO_ENGINES: &str = "None of the search engines that SearXNG asks answered, so this wasn't done.";

/// Search with someone's own SearXNG.
pub async fn search(server: &Address, query: &str) -> Result<Vec<Found>, String> {
    let answer = answer(server, query).await?;
    let results = found(NAME, &answer["results"], |result| {
        let text = |name: &str| result[name].as_str().unwrap_or_default();

        Found::new(
            text("title"),
            text("url"),
            text("content"),
            result["publishedDate"].as_str(),
        )
    })?;
    let silent = answer["unresponsive_engines"].as_array().map_or(0, Vec::len);

    if results.is_empty() && silent > 0 {
        return Err(NO_ENGINES.to_owned());
    }

    Ok(results)
}

/// Whether it's there and can be searched, whatever it finds.
pub async fn check(server: &Address) -> Result<(), String> {
    let answer = answer(server, "test").await?;

    answer["results"]
        .is_array()
        .then_some(())
        .ok_or_else(|| unreadable(NAME))
}

/// A proxy for the internet can't reach what runs beside Nanocrew.
fn is_here(server: &Address) -> bool {
    server.url.starts_with("http://127.0.0.1:")
}

async fn answer(server: &Address, query: &str) -> Result<Value, String> {
    let address = format!("{}/search", server.url);
    let address = Url::parse_with_params(&address, [("q", query), ("format", "json")])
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
