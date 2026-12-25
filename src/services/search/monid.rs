use std::time::Duration;

use laravel::http::client::{self, PendingRequest};
use serde_json::{Value, json};
use tokio::time::Instant;

use super::{
    Answer, Charge, Found, Lookup, MAX_COST, RESULTS, ServicePage, TIMEOUT, ask, dollars, first, found, may_have_cost,
    too_expensive, unreadable,
};

const NAME: &str = "Monid";
const ADDRESS: &str = "https://api.monid.ai/v1";

/// Monid leaves the choice of a service to us. This one both searches and reads pages, so nobody else
/// gets the words. Each request has one fixed price there, which is a tenth of a cent.
const PROVIDER: &str = "parallel";
const PROVIDER_NAME: &str = "Parallel";

/// The most it takes as keywords. It takes more as an objective.
const MAX_KEYWORDS_CHARS: usize = 200;
/// Longer than any page Nanocrew keeps, and short enough for an answer to get here.
const MAX_PAGE_CHARS: u32 = 400_000;

const LOOK_AGAIN_AFTER: Duration = Duration::from_secs(1);

pub async fn search(key: &str, query: &str) -> Result<Lookup<Vec<Found>>, String> {
    let keywords: String = query.chars().take(MAX_KEYWORDS_CHARS).collect();
    let mut body = json!({
        "search_queries": [keywords],
        // The other good ones cost five times as much...
        "mode": "fast",
        // Each one after the tenth costs extra...
        "advanced_settings": { "max_results": RESULTS },
    });

    if keywords != query {
        body["objective"] = json!(query);
    }

    let answer = run(key, "/search", body).await?;
    let results = found(NAME, &answer.found["results"], |result| {
        Found::new(
            result["title"].as_str().unwrap_or_default(),
            result["url"].as_str()?,
            &first(result, &["excerpts"]).unwrap_or_default(),
            result["publish_date"].as_str(),
        )
    })?;

    Ok(Lookup {
        found: results,
        cost: answer.cost,
    })
}

/// Read a page, scripts and all. A PDF costs no more than any other page.
pub async fn read(key: &str, address: &str) -> Result<Lookup<ServicePage>, String> {
    let body = json!({
        "urls": [address],
        "mode": "fast",
        "advanced_settings": { "full_content": { "max_chars_per_result": MAX_PAGE_CHARS } },
    });
    let answer = run(key, "/extract", body).await?;
    let pages = answer.found["results"].as_array().ok_or_else(|| unreadable(NAME))?;
    let page = pages
        .first()
        .ok_or_else(|| format!("{NAME} couldn't get the page either."))?;

    Ok(Lookup {
        found: ServicePage {
            address: first(page, &["final_url", "url"]),
            title: first(page, &["title"]).unwrap_or_default(),
            text: first(page, &["full_content", "excerpts"]).ok_or_else(|| unreadable(NAME))?,
        },
        cost: answer.cost,
    })
}

/// Pay for one run, and wait for what it brings. Nothing here ever starts a second one.
async fn run(key: &str, endpoint: &str, body: Value) -> Result<Lookup<Value>, String> {
    let until = Instant::now() + TIMEOUT;
    let request = client::post(format!("{ADDRESS}/run"))
        // If something on the way sends it twice, it still only costs once...
        .header("idempotency-key", laravel::str::random(32))
        .json(json!({
            "provider": PROVIDER,
            "endpoint": endpoint,
            "maxCost": MAX_COST,
            "input": { "body": body },
        }));
    let mut run = send(key, Charge::Paid, request).await.and_then(started)?;

    if is_going(&run) {
        run = finished(key, &run, until).await?;
    }

    outcome(run)
}

async fn send(key: &str, charge: Charge, request: PendingRequest) -> Result<Answer, String> {
    ask(NAME, charge, request.header("authorization", format!("Bearer {key}"))).await
}

/// The run in an answer, or why there is none. A run comes with the status of the service behind it, so
/// a 401 or 402 with one says nothing about the key or the credit here.
fn started(answer: Answer) -> Result<Value, String> {
    if answer.body["status"].is_string() {
        return Ok(answer.body);
    }

    if answer.body["errorCode"] == "MAX_COST_EXCEEDED" {
        return Err(too_expensive(NAME));
    }

    answer.paid()
}

fn is_going(run: &Value) -> bool {
    matches!(run["status"].as_str(), Some("READY" | "RUNNING" | "STOPPING"))
}

/// Look at a run until it's over, which costs nothing.
async fn finished(key: &str, run: &Value, until: Instant) -> Result<Value, String> {
    let id = run["runId"].as_str().filter(|id| is_id(id));
    let address = format!("{ADDRESS}/runs/{}", id.ok_or_else(|| unreadable(NAME))?);

    let looks = async {
        loop {
            tokio::time::sleep(LOOK_AGAIN_AFTER).await;

            match send(key, Charge::Free, client::get(&address)).await {
                // It's paid for, so one look that fails is no reason to give up...
                Err(_) => {}
                Ok(answer) if matches!(answer.status, 429 | 500..) => {}
                Ok(answer) if is_going(&answer.body) => {}
                Ok(answer) if answer.body["status"].is_string() => return Ok(answer.body),
                Ok(_) => {
                    return Err(may_have_cost(&format!(
                        "{NAME} started this, but doesn't say what came of it, so there are no results."
                    )));
                }
            }
        }
    };

    tokio::time::timeout_at(until, looks).await.map_err(|_| {
        may_have_cost(&format!(
            "{NAME} is still working on this, and Nanocrew doesn't wait any longer."
        ))
    })?
}

/// It becomes part of an address.
fn is_id(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
}

/// What a run brought, and its price. What Monid or the service says about a problem stays out of it.
fn outcome(mut run: Value) -> Result<Lookup<Value>, String> {
    let status = run["providerResponse"]["httpStatus"].as_u64();

    match run["status"].as_str() {
        Some("COMPLETED") if status.is_none_or(|status| matches!(status, 200..=299)) => Ok(Lookup {
            cost: run["cost"]["value"].as_f64().and_then(price),
            found: run["output"].take(),
        }),
        Some("COMPLETED") => Err(format!(
            "{PROVIDER_NAME}, which {NAME} asked, answered with error {}, so there are no results.",
            status.unwrap_or_default()
        )),
        Some("BLOCKED") => Err(format!(
            "{NAME} refused, because its balance, or a budget or limit set there, is used up, so this \
             wasn't done. Tell your owner."
        )),
        Some("FAILED" | "STOPPED" | "TIMED_OUT") => {
            Err(format!("{NAME} couldn't finish this, so there are no results."))
        }
        _ => Err(unreadable(NAME)),
    }
}

fn price(value: f64) -> Option<String> {
    dollars((value * 1_000_000.0).round() as u64)
}

#[cfg(test)]
mod tests {
    use laravel::http::client::Request;

    use super::*;

    #[test]
    fn a_run_that_goes_on_is_given_up_and_never_started_again() {
        let app = crate::testing::create();

        tokio::runtime::Runtime::new()
            .expect("a runtime")
            .block_on(app.scope(wait_in_vain));
    }

    async fn wait_in_vain() {
        let going = json!({ "runId": "01JGXYZ", "status": "RUNNING" });
        let http = client::fake()
            .with(
                "api.monid.ai/v1/runs/01JGXYZ",
                client::sequence()
                    .push(client::response().status(429))
                    .push(going.clone()),
            )
            .prevent_stray_requests();
        let until = Instant::now() + LOOK_AGAIN_AFTER * 5 / 2;

        let answer = finished("not-a-real-key", &going, until).await;

        assert!(answer.is_err_and(|reason| reason.contains("still working")));
        http.assert_sent_count(2);
        http.assert_not_sent(|request: &Request| request.method() == "POST");
    }

    #[test]
    fn only_an_id_becomes_part_of_an_address() {
        assert!(is_id("01JGXYZABCDEFGHJKMNPQRSTVW"));

        for id in ["", "../wallet", "a?b", "a/stop", "a b"] {
            assert!(!is_id(id), "{id}");
        }
    }
}
