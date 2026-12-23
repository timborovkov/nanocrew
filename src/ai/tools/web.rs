use laravel::ai::{self, ToolContext};
use serde_json::{Value, json};

use crate::actions::{web_pages, web_search as searches};
use crate::ai::NanoAgent;
use crate::services::sandbox::UNTRUSTED;

/// Search the web. Returns the title and address of each page found, with a few lines from it. To
/// know more, read the page with fetch_page.
#[ai::tool(sequential)]
pub async fn web_search(
    agent: &NanoAgent,
    call: ToolContext,
    /// What to look for, in a few words. Leave out anything private.
    #[validate(min_length = 1, max_length = 400)]
    query: String,
) -> laravel::Result<Value> {
    agent.check(&call, "web_search", json!({ "query": query })).await?;

    let found = searches::search(&agent.gate, &query).await?;

    let mut answer = json!({ "warning": UNTRUSTED, "service": found.service, "results": found.results });

    if let Some(cost) = found.cost {
        answer["cost"] = json!(cost);
    }

    Ok(answer)
}

/// Read a page on the web as text, without your browser. It can't run scripts or sign in.
#[ai::tool(sequential)]
pub async fn fetch_page(
    agent: &NanoAgent,
    call: ToolContext,
    /// The full address, starting with https://.
    #[validate(min_length = 1, max_length = 2000)]
    address: String,
    /// To read on in a long page, the number that came as next. Leave it out otherwise.
    from: Option<u32>,
) -> laravel::Result<Value> {
    agent.check(&call, "fetch_page", json!({ "address": address })).await?;

    let page = web_pages::read(&agent.gate, &address, from.unwrap_or(0) as usize).await?;

    Ok(json!({ "warning": UNTRUSTED, "page": page }))
}
