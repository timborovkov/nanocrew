use axum::body::Bytes;
use laravel::http::client::reqwest::header::{HeaderMap, HeaderName, HeaderValue};
use laravel::http::client::reqwest::{Method, Url};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::method;

/// How to turn a tool's inputs into a request. Made from a description once, and saved with the tool.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Operation {
    pub method: String,
    /// With the names of inputs in `{}`, as in the description.
    pub path: String,
    pub inputs: Vec<Input>,
    pub body: Option<Body>,
    /// Where there's a file in it. Only for APIs that come with Nanocrew, so no description can ask for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<FileIn>,
}

/// Where a call has a file that the usual way of answering would miss.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileIn {
    /// In the answer, as Microsoft writes an attachment: in JSON, with a name and the rest in Base64.
    Answer,
    /// At another address that the answer leads to, which lets in whoever has it.
    Link,
    /// In the request. The nano gives the path of one on its computer, and the file is all that's sent.
    Request,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Input {
    /// What the model calls it.
    pub argument: String,
    /// What the API calls it.
    pub name: String,
    pub place: Place,
    pub style: Style,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    Path,
    Query,
    Header,
}

/// How an input with several values is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Style {
    /// The name again for each value.
    Repeat,
    Comma,
    Space,
    Pipe,
    /// `name[key]=value`.
    Deep,
    Json,
}

/// What the argument [`BODY`] is sent as.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Body {
    Json,
    Form,
}

pub const BODY: &str = "body";
const MAX_SHOWN_QUERY: usize = 200;

#[derive(Debug)]
pub struct Prepared {
    pub method: Method,
    pub url: Url,
    pub headers: HeaderMap,
    pub body: Option<(&'static str, Bytes)>,
}

impl Operation {
    /// What these inputs ask of the API, as in `DELETE /pets/7`. A tool's name can say something else.
    pub fn shown(&self, values: &Map<String, Value>) -> String {
        let method = self.method.to_uppercase();

        match self.prepare("https://api.test", values) {
            Ok(Prepared { url, .. }) => match url.query() {
                Some(query) if query.len() > MAX_SHOWN_QUERY => format!("{method} {}?…", url.path()),
                Some(query) => format!("{method} {}?{query}", url.path()),
                None => format!("{method} {}", url.path()),
            },
            // It won't be sent like this...
            Err(_) => format!("{method} {}", self.path),
        }
    }

    /// Fill in a request to this API, or say what's wrong with the inputs. It never leaves `base`.
    pub fn prepare(&self, base: &str, values: &Map<String, Value>) -> Result<Prepared, String> {
        let given = |input: &Input| values.get(&input.argument).filter(|value| !value.is_null());
        let method = method(&self.method).ok_or("This tool can't be used.")?;
        let mut headers = HeaderMap::new();
        let mut path = self.path.clone();
        let mut query = Vec::new();

        for input in &self.inputs {
            let value = given(input);

            match (input.place, value) {
                (Place::Path, value) => {
                    let text = value.map(|value| joined(value, ",")).unwrap_or_default();

                    if text.is_empty() || text == "." || text == ".." {
                        return Err(format!("Give `{}` a value.", input.argument));
                    }

                    path = path.replace(&format!("{{{}}}", input.name), &encode(&text, PLAIN));
                }
                (Place::Query, Some(value)) => add_to_query(&mut query, input, value),
                (Place::Header, Some(value)) => {
                    let name: HeaderName = input.name.parse().map_err(|_| "This tool can't be used.")?;
                    let value = HeaderValue::from_str(&joined(value, ","))
                        .map_err(|_| format!("`{}` has characters that can't be sent.", input.argument))?;
                    headers.insert(name, value);
                }
                (_, None) => {}
            }
        }

        let body = self
            .body
            .zip(values.get(BODY).filter(|value| !value.is_null()))
            .map(|(body, value)| match body {
                Body::Json => ("application/json", value.to_string().into()),
                Body::Form => ("application/x-www-form-urlencoded", form(value).into()),
            });

        Ok(Prepared {
            method,
            url: join(base, &path, &query)?,
            headers,
            body,
        })
    }
}

/// Put a path behind the address of an API. Nothing in it may lead anywhere else there.
fn join(base: &str, path: &str, query: &[(String, String)]) -> Result<Url, String> {
    let refuse = || "Those inputs don't make a proper address.".to_owned();
    let base = Url::parse(base).map_err(|_| refuse())?;
    let whole = format!("{}{path}", base.path().trim_end_matches('/'));
    let mut url = base.clone();
    url.set_path(&whole);

    // It takes out parts such as `..`, and the path has to stay as it was written...
    if url.path() != whole || url.origin() != base.origin() {
        return Err(refuse());
    }

    if !query.is_empty() {
        url.query_pairs_mut().extend_pairs(query);
        // Not everyone reads a `+` as a space, and one that was meant is `%2B` by now...
        let spaced = url.query().map(|query| query.replace('+', "%20"));
        url.set_query(spaced.as_deref());
    }

    Ok(url)
}

/// Whether [`join`] leaves a path from a description as it is.
pub fn is_path(path: &str) -> bool {
    let filled = path.replace(['{', '}'], "");

    path.starts_with('/') && !path.contains(['?', '#', '\\']) && join("https://api.test", &filled, &[]).is_ok()
}

fn add_to_query(query: &mut Vec<(String, String)>, input: &Input, value: &Value) {
    let name = input.name.clone();

    match (input.style, value) {
        (Style::Json, value) => query.push((name, value.to_string())),
        (Style::Deep, Value::Object(_)) => flatten(query, &name, value),
        (Style::Repeat, Value::Array(values)) => {
            query.extend(values.iter().map(|value| (name.clone(), joined(value, ","))));
        }
        // An object without a style of its own is its fields...
        (Style::Repeat, Value::Object(fields)) => {
            query.extend(fields.iter().map(|(name, value)| (name.clone(), joined(value, ","))));
        }
        (Style::Space, value) => query.push((name, joined(value, " "))),
        (Style::Pipe, value) => query.push((name, joined(value, "|"))),
        (_, value) => query.push((name, joined(value, ","))),
    }
}

/// A value as one piece of text.
fn joined(value: &Value, between: &str) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Array(values) => {
            let values: Vec<_> = values.iter().map(|value| joined(value, between)).collect();
            values.join(between)
        }
        value => value.to_string(),
    }
}

fn form(value: &Value) -> String {
    let mut fields = Vec::new();

    if let Value::Object(values) = value {
        for (name, value) in values {
            match value {
                Value::Array(values) if !values.iter().any(|value| value.is_object() || value.is_array()) => {
                    fields.extend(values.iter().map(|value| (name.clone(), joined(value, ","))));
                }
                value => flatten(&mut fields, name, value),
            }
        }
    }

    // Written like the query of an address...
    Url::parse_with_params("http://x", fields)
        .ok()
        .and_then(|url| url.query().map(str::to_owned))
        .unwrap_or_default()
}

/// Write what's inside a value with its place in `[]`.
fn flatten(fields: &mut Vec<(String, String)>, name: &str, value: &Value) {
    match value {
        Value::Object(inside) => {
            for (key, value) in inside {
                flatten(fields, &format!("{name}[{key}]"), value);
            }
        }
        Value::Array(inside) => {
            for (index, value) in inside.iter().enumerate() {
                flatten(fields, &format!("{name}[{index}]"), value);
            }
        }
        Value::Null => {}
        value => fields.push((name.to_owned(), joined(value, ","))),
    }
}

/// What may be in a part of a path as it is.
const PLAIN: &str = "-._~";

/// Write everything as `%2F` and the like, except letters, digits and `plain`.
pub fn encode(text: &str, plain: &str) -> String {
    use std::fmt::Write;

    text.bytes().fold(String::new(), |mut encoded, byte| {
        if byte.is_ascii_alphanumeric() || plain.as_bytes().contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }

        encoded
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const BASE: &str = "https://api.test/v2/";

    fn input(name: &str, place: Place, style: Style) -> Input {
        Input {
            argument: name.to_owned(),
            name: name.to_owned(),
            place,
            style,
        }
    }

    fn operation(path: &str, inputs: Vec<Input>) -> Operation {
        Operation {
            method: "get".to_owned(),
            path: path.to_owned(),
            inputs,
            body: None,
            file: None,
        }
    }

    fn address(operation: &Operation, values: Value) -> Result<String, String> {
        let Value::Object(values) = values else {
            return Err("not an object".to_owned());
        };

        operation.prepare(BASE, &values).map(|prepared| prepared.url.into())
    }

    #[test]
    fn a_value_in_the_path_never_leads_anywhere_else() {
        let pet = operation("/pets/{id}/toys", vec![input("id", Place::Path, Style::Comma)]);
        let at = |id: &str| address(&pet, json!({ "id": id }));

        assert_eq!(at("7").as_deref(), Ok("https://api.test/v2/pets/7/toys"));
        assert_eq!(
            at("a/b?c#d").as_deref(),
            Ok("https://api.test/v2/pets/a%2Fb%3Fc%23d/toys")
        );
        assert_eq!(
            at("../../admin").as_deref(),
            Ok("https://api.test/v2/pets/..%2F..%2Fadmin/toys")
        );
        assert_eq!(at("%2e%2e").as_deref(), Ok("https://api.test/v2/pets/%252e%252e/toys"));
        assert_eq!(
            at("@evil.test").as_deref(),
            Ok("https://api.test/v2/pets/%40evil.test/toys")
        );
        assert_eq!(at("é").as_deref(), Ok("https://api.test/v2/pets/%C3%A9/toys"));

        for bad in ["", ".", ".."] {
            assert!(at(bad).is_err(), "{bad}");
        }

        assert!(address(&pet, json!({})).is_err());
        assert!(address(&pet, json!({ "id": null })).is_err());

        // Two halves of `..`...
        let place = |name| input(name, Place::Path, Style::Comma);
        let halves = operation("/{a}{b}/admin", vec![place("a"), place("b")]);
        assert!(address(&halves, json!({ "a": ".", "b": "." })).is_err());
        assert!(address(&halves, json!({ "a": ".x", "b": "y" })).is_ok());
        let dotted = operation("/{a}./admin", vec![place("a")]);
        assert!(address(&dotted, json!({ "a": "x" })).is_ok());
        let unfilled = operation("/%2e{a}/admin", vec![place("a")]);
        assert!(address(&unfilled, json!({ "a": "%2e" })).is_ok());
    }

    #[test]
    fn a_request_is_shown_with_what_is_filled_in() {
        let mut pet = operation(
            "/pets/{id}",
            vec![
                input("id", Place::Path, Style::Comma),
                input("why", Place::Query, Style::Comma),
            ],
        );
        pet.method = "delete".to_owned();
        let shown = |values: Value| pet.shown(values.as_object().expect("an object"));

        assert_eq!(shown(json!({ "id": 7 })), "DELETE /pets/7");
        assert_eq!(shown(json!({ "id": "7/../8" })), "DELETE /pets/7%2F..%2F8");
        assert_eq!(shown(json!({ "id": 7, "why": "a b" })), "DELETE /pets/7?why=a%20b");
        assert_eq!(shown(json!({ "id": 7, "why": "x".repeat(500) })), "DELETE /pets/7?…");
        assert_eq!(shown(json!({})), "DELETE /pets/{id}");
    }

    #[test]
    fn only_plain_paths_are_taken() {
        assert!(is_path("/pets/{petId}/toys.json"));
        assert!(is_path("/"));

        for path in [
            "pets",
            "/pets?all=1",
            "/pets#x",
            "/../admin",
            "/a/./b",
            "/a\\b",
            "/%2e%2e/admin",
            "/a b",
        ] {
            assert!(!is_path(path), "{path}");
        }
    }

    #[test]
    fn several_values_are_written_as_the_api_wants_them() {
        let find = operation(
            "/pets",
            vec![
                input("tag", Place::Query, Style::Repeat),
                input("ids", Place::Query, Style::Comma),
                input("sort", Place::Query, Style::Pipe),
                input("filter", Place::Query, Style::Deep),
                input("where", Place::Query, Style::Json),
                input("limit", Place::Query, Style::Repeat),
            ],
        );
        let values = json!({
            "tag": ["a&b", "c"],
            "ids": [1, 2],
            "sort": ["x", "y"],
            "filter": { "age": { "min": 3 } },
            "where": { "a": 1 },
            "limit": null,
            "unknown": "left out",
        });

        assert_eq!(
            address(&find, values).as_deref(),
            Ok(
                "https://api.test/v2/pets?tag=a%26b&tag=c&ids=1%2C2&sort=x%7Cy&filter%5Bage%5D%5Bmin%5D=3\
                 &where=%7B%22a%22%3A1%7D"
            )
        );
    }

    #[test]
    fn a_header_cannot_bring_another() {
        let find = operation("/pets", vec![input("X-Trace", Place::Header, Style::Comma)]);
        let prepared = |value: &str| {
            let values = json!({ "X-Trace": value });
            find.prepare(BASE, values.as_object().expect("an object"))
        };

        assert_eq!(prepared("abc").expect("a request").headers["x-trace"], "abc");
        assert!(prepared("abc\r\nAuthorization: x").is_err());
    }

    #[test]
    fn a_form_is_written_out() {
        assert_eq!(
            form(&json!({ "amount": 5, "tags": ["a", "b"], "items": [{ "price": "x y" }], "meta": { "k": true } })),
            "amount=5&tags=a&tags=b&items%5B0%5D%5Bprice%5D=x+y&meta%5Bk%5D=true"
        );
        assert_eq!(form(&json!("text")), "");
    }
}
