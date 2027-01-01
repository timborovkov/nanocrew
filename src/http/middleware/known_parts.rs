use std::collections::{BTreeMap, HashSet};
use std::hash::{BuildHasher, RandomState};
use std::sync::LazyLock;

use axum::body::{Body, to_bytes};
use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use laravel::http::header::{CONTENT_LENGTH, HeaderValue};
use laravel::http::{Next, Request, Response, middleware};
use serde_json::Value;
use serde_json::value::RawValue;

/// The names of the parts a page has, one after the other. It's in the answer too if that leaves some out.
const HEADER: &str = "x-parts";

/// Anything shorter is hardly longer than its name.
const MIN_BYTES: usize = 200;

/// How far to look for parts: into a prop, into each field of it, and into each thing in that.
const DEPTH: usize = 3;

const NAME_BYTES: usize = 6;
/// The same in base64.
const NAME_LENGTH: usize = 8;

/// Another one in each process, so nobody can write two texts that get the same name, and have a page
/// show the older one in place of the newer.
static NAMES: LazyLock<RandomState> = LazyLock::new(RandomState::new);

/// When an open page reads some of itself again, leave out what it already has. Most of a long chat is the
/// same each time. `lib/parts.ts` asks for this, and puts the page together again.
///
/// The answer has `null` for each of those, and in `parts` the names of all parts, in the places they're at.
#[middleware]
pub async fn leave_out_known_parts(request: Request, next: Next) -> laravel::Result<Response> {
    let known = request
        .header("x-inertia-partial-data")
        .and(request.header(HEADER))
        .map(ToOwned::to_owned);
    let response = next.run(request).await;

    let Some(known) = known.filter(|_| response.status().is_success() && response.headers().contains_key("x-inertia"))
    else {
        return Ok(response);
    };
    let (mut head, body) = response.into_http().into_parts();
    let body = to_bytes(body, usize::MAX).await?;

    let body = match without_known(&body, &known) {
        Some(shorter) => {
            head.headers.remove(CONTENT_LENGTH);
            head.headers.insert(HEADER, HeaderValue::from_static("1"));
            Body::from(shorter)
        }
        None => Body::from(body),
    };

    Ok(Response::from_http(axum::http::Response::from_parts(head, body)))
}

fn without_known(page: &[u8], known: &str) -> Option<Vec<u8>> {
    let mut page: BTreeMap<String, Box<RawValue>> = serde_json::from_slice(page).ok()?;
    let known: HashSet<&[u8]> = known.as_bytes().chunks(NAME_LENGTH).collect();
    let Cut { rest, parts } = cut(page.get("props")?, &known, DEPTH).filter(|cut| cut.parts.is_object())?;

    page.insert("props".to_owned(), rest);
    page.insert("parts".to_owned(), serde_json::value::to_raw_value(&parts).ok()?);

    serde_json::to_vec(&page).ok()
}

/// Something without the parts that are known, and the names of those it has or had.
struct Cut {
    rest: Box<RawValue>,
    parts: Value,
}

/// Nothing if there's no part in it. The text of each stays just as it is.
fn cut(whole: &RawValue, known: &HashSet<&[u8]>, depth: usize) -> Option<Cut> {
    let text = whole.get();

    if text.len() < MIN_BYTES {
        return None;
    }

    if depth > 0 {
        if let Ok(mut fields) = serde_json::from_str::<BTreeMap<String, Box<RawValue>>>(text) {
            let mut parts = serde_json::Map::new();

            for (name, field) in &mut fields {
                if let Some(cut) = cut(field, known, depth - 1) {
                    *field = cut.rest;
                    parts.insert(name.clone(), cut.parts);
                }
            }

            if !parts.is_empty() {
                let rest = serde_json::value::to_raw_value(&fields).ok()?;

                return Some(Cut {
                    rest,
                    parts: Value::Object(parts),
                });
            }
        } else if let Ok(mut items) = serde_json::from_str::<Vec<Box<RawValue>>>(text) {
            let parts: Vec<Value> = items
                .iter_mut()
                .map(|item| match cut(item, known, depth - 1) {
                    Some(cut) => {
                        *item = cut.rest;
                        cut.parts
                    }
                    None => Value::Null,
                })
                .collect();

            if parts.iter().any(|part| !part.is_null()) {
                let rest = serde_json::value::to_raw_value(&items).ok()?;

                return Some(Cut {
                    rest,
                    parts: Value::Array(parts),
                });
            }
        }
    }

    let name = BASE64_URL_SAFE_NO_PAD.encode(&NAMES.hash_one(text).to_le_bytes()[..NAME_BYTES]);
    let rest = if known.contains(name.as_bytes()) {
        RawValue::NULL.to_owned()
    } else {
        whole.to_owned()
    };

    Some(Cut {
        rest,
        parts: Value::String(name),
    })
}
