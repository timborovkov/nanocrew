use laravel::http::client;
use serde_json::{Value, json};

use super::{Answer, Charge, Found, Lookup, RESULTS, ServicePage, ask, found, unreadable};

const NAME: &str = "Firecrawl";
const ADDRESS: &str = "https://api.firecrawl.dev/v2";

/// Each page of a PDF costs extra.
const MAX_PDF_PAGES: u32 = 5;

/// Search with Firecrawl. Without a key it's free, up to a limit a day that it doesn't name.
pub async fn search(key: Option<&str>, query: &str) -> Result<Lookup<Vec<Found>>, String> {
    let answer = send(
        key,
        "search",
        json!({ "query": query, "limit": RESULTS, "sources": ["web"] }),
    )
    .await?;
    let results = found(NAME, &answer["data"]["web"], |result| {
        let text = |name: &str| result[name].as_str().unwrap_or_default();

        Found::new(text("title"), text("url"), text("description"), None)
    })?;

    Ok(Lookup {
        found: results,
        cost: credits(&answer["creditsUsed"]),
    })
}

/// Read a page the way a browser would, scripts and all.
pub async fn read(key: Option<&str>, address: &str) -> Result<Lookup<ServicePage>, String> {
    let body = json!({
        "url": address,
        "formats": ["markdown"],
        "parsers": [{ "type": "pdf", "maxPages": MAX_PDF_PAGES }],
        // The page is only for this nano...
        "storeInCache": false,
    });
    let answer = send(key, "scrape", body).await?;
    let page = &answer["data"];
    let about = |name: &str| page["metadata"][name].as_str();

    if page["metadata"]["statusCode"]
        .as_u64()
        .is_some_and(|status| status >= 400)
    {
        return Err(format!("{NAME} couldn't get the page either."));
    }

    Ok(Lookup {
        found: ServicePage {
            address: about("url").or_else(|| about("sourceURL")).map(str::to_owned),
            title: about("title").unwrap_or_default().to_owned(),
            text: page["markdown"].as_str().ok_or_else(|| unreadable(NAME))?.to_owned(),
        },
        cost: credits(&page["metadata"]["creditsUsed"]),
    })
}

async fn send(key: Option<&str>, what: &str, body: Value) -> Result<Value, String> {
    let mut request = client::post(format!("{ADDRESS}/{what}")).json(body);

    if let Some(key) = key {
        request = request.header("authorization", format!("Bearer {key}"));
    }

    let charge = if key.is_some() { Charge::Paid } else { Charge::Free };

    ask(NAME, charge, request).await.and_then(Answer::paid)
}

fn credits(used: &Value) -> Option<String> {
    match used.as_u64()? {
        0 => None,
        1 => Some("1 credit".to_owned()),
        used => Some(format!("{used} credits")),
    }
}
