use laravel::http::client;
use serde_json::json;

use super::{Charge, Found, RESULTS, ask, found};

const NAME: &str = "Keenable";
const ADDRESS: &str = "https://api.keenable.ai/v1/search/public";

/// Search with Keenable, which wants no key. It keeps the words and this server's address.
/// How many it takes is up to it: 1,000 an hour from one address when this was written.
pub async fn search(query: &str) -> Result<Vec<Found>, String> {
    let request = client::post(ADDRESS)
        // It wants to know which app asks. Say nothing here about the install or who uses it...
        .header("x-keenable-title", "Nanocrew")
        .json(json!({ "query": query, "max_results": RESULTS, "snippet_max_length": 500 }));

    found(
        NAME,
        &ask(NAME, Charge::Free, request).await?.accepted()?["results"],
        |result| {
            let text = |name: &str| result[name].as_str().unwrap_or_default();

            Found::new(
                text("title"),
                text("url"),
                text("snippet"),
                result["published_at"].as_str(),
            )
        },
    )
}
