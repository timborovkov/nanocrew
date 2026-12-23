//! Reads an OpenAPI description. Everything in it is a stranger's words, and can be of any size.

use std::collections::HashSet;

use laravel::http::client::reqwest::Url;
use rmcp::model::Tool;
use serde_json::{Map, Value, json};

use super::document::{Document, Unreadable};
use super::request::{BODY, Body, Input, Operation, Place, Style, is_path};
use super::shapes::{Names, Shapes, shorten};
use super::steps::took;
use super::{method, plain};
use crate::models::SignIn;
use crate::services::mcp::schemas::{self, Offered};
use crate::services::mcp::{MAX_TOOLS, read_header_name};

pub const NOT_ONE: &str = "That isn't an OpenAPI description. It's a file in JSON or YAML, often called openapi.json.";
const TOO_OLD: &str = "That's a description in an older form, Swagger 2. Nanocrew reads OpenAPI 3.";
const EMPTY: &str = "That description has no operations in it that Nanocrew can use.";
const TOO_BIG: &str = "There's more in that description than Nanocrew can read.";

const ELSEWHERE: &str = "It's at another address than the rest of this API.";
const NOT_PROPER: &str = "Its inputs aren't described properly.";
const NOT_JSON: &str = "It takes a file, and Nanocrew can't send that.";
const TOO_MUCH: &str = "Its inputs take up too much room.";

const METHODS: [&str; 5] = ["get", "post", "put", "patch", "delete"];
const MAX_INPUT_NAME: usize = 60;
const MAX_TOOL_NAME: usize = 120;

// Many operations can share one huge thing, so nothing is read for each without an end. The biggest
// descriptions that people use stay far below all of these.
const MAX_ADDRESS_BYTES: usize = 2048;
const MAX_NAME_BYTES: usize = 1000;
const MAX_PARAMETERS: usize = 200;
const MAX_TEXT_CHARS: usize = 4000;
/// How many kinds of body, and how many ways to sign in, are looked at.
const MAX_CHOICES: usize = 100;
/// How many operations are compared to find the ones to read. The rest is only counted.
const MAX_LISTED: usize = 10_000;
/// How many are read to find [`MAX_TOOLS`] that can be used.
const MAX_READ: usize = 3 * MAX_TOOLS;

/// What an API says about itself, and the tools that makes.
#[derive(Debug)]
pub struct Description {
    pub title: String,
    /// Where the API is, going by its description.
    pub address: Option<String>,
    pub sign_in: SignIn,
    pub header_name: Option<String>,
    /// What to know about signing in.
    pub advice: Option<&'static str>,
    pub tools: Vec<Offered>,
    /// How many operations there was no room for.
    pub left_out: usize,
}

/// Read a description that came from `place`, if it has an address.
pub fn read(text: &str, place: Option<&str>) -> Result<Description, &'static str> {
    let document = Document::read(text).map_err(|reason| match reason {
        Unreadable::NotOne => NOT_ONE,
        Unreadable::TooMuch => TOO_BIG,
    })?;
    let root = &document.root;

    if root.get("swagger").is_some() {
        return Err(TOO_OLD);
    }

    // YAML makes a number of `3.0`...
    let version = root.get("openapi").map(|version| match version {
        Value::String(version) => version.clone(),
        version => version.to_string(),
    });

    if !version.is_some_and(|version| version.starts_with('3')) {
        return Err(NOT_ONE);
    }

    let place = place.and_then(|place| Url::parse(place).ok());
    let address = address_in(root, place.as_ref());
    let signs = Signs::of(&document);
    let (tools, left_out) = tools(&document, address.as_ref(), place.as_ref(), &signs.names);

    if tools.is_empty() {
        return Err(if document.is_spent() { TOO_BIG } else { EMPTY });
    }

    Ok(Description {
        title: shorten(root["info"]["title"].as_str().unwrap_or_default(), 60),
        address: address.map(|address| plain(&address).to_owned()),
        left_out,
        sign_in: signs.sign_in,
        header_name: signs.header_name,
        advice: signs.advice,
        tools,
    })
}

/// Where the first of its servers is, with the usual values filled in.
fn address_in(described: &Value, place: Option<&Url>) -> Option<Url> {
    let server = described["servers"].get(0);
    let address = server.and_then(|server| server["url"].as_str()).unwrap_or("/");
    let address = filled_in(address, server.map_or(&Value::Null, |server| &server["variables"]))?;
    let mut address = match place {
        Some(place) => place.join(&address).ok()?,
        None => Url::parse(&address).ok()?,
    };
    address.set_query(None);
    address.set_fragment(None);

    matches!(address.scheme(), "http" | "https").then_some(address)
}

/// An address with the usual value of each of its variables. Nothing in a value is a variable again:
/// a few that lead to each other would make more text than there's memory. `None` if a part stays
/// open, because its owner fills that in, or if it gets too long.
fn filled_in(address: &str, variables: &Value) -> Option<String> {
    if address.len() > MAX_ADDRESS_BYTES {
        return None;
    }

    let mut pieces = address.split('{');
    let mut parts = vec![pieces.next()?];

    for piece in pieces {
        let (name, rest) = piece.split_once('}')?;
        let usual = variables[name]["default"].as_str()?;
        parts.extend([usual, rest]);
    }

    let bytes: usize = parts.iter().map(|part| part.len()).sum();

    (bytes <= MAX_ADDRESS_BYTES && !parts.iter().any(|part| part.contains('{'))).then(|| parts.concat())
}

/// How an API wants to know who's asking.
struct Signs {
    sign_in: SignIn,
    header_name: Option<String>,
    advice: Option<&'static str>,
    /// The headers and other inputs that carry a key. No tool may have them.
    names: HashSet<String>,
}

impl Signs {
    fn of(document: &Document) -> Self {
        let schemes: Vec<(&String, &Value)> = document.root["components"]["securitySchemes"]
            .as_object()
            .into_iter()
            .flatten()
            .take(MAX_CHOICES)
            .filter_map(|(name, scheme)| Some((name, document.resolve(scheme)?)))
            .filter(|(_, scheme)| {
                let name = scheme["name"].as_str().unwrap_or_default();
                name.len() <= MAX_NAME_BYTES
            })
            .collect();
        let names = schemes
            .iter()
            .filter(|(_, scheme)| scheme["type"] == "apiKey")
            .filter_map(|(_, scheme)| Some(scheme["name"].as_str()?.to_lowercase()))
            .collect();

        // The ones it asks for everywhere come before the ones it only knows about...
        let wanted: HashSet<&String> = document.root["security"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_object)
            .flat_map(Map::keys)
            .collect();
        let (first, others): (Vec<_>, Vec<_>) = schemes.into_iter().partition(|(name, _)| wanted.contains(name));
        let ways: Vec<Self> = first
            .into_iter()
            .chain(others)
            .filter_map(|(_, scheme)| Self::read(scheme))
            .collect();
        let usable = ways.iter().position(|way| way.advice.is_none()).unwrap_or_default();

        Self {
            names,
            ..ways.into_iter().nth(usable).unwrap_or(Self {
                sign_in: SignIn::None,
                header_name: None,
                advice: None,
                names: HashSet::new(),
            })
        }
    }

    fn read(scheme: &Value) -> Option<Self> {
        let scheme_name = scheme["scheme"].as_str().unwrap_or_default().to_ascii_lowercase();
        let header = |name: &str| Some(read_header_name(name)?.to_string());
        let (sign_in, header_name, advice) = match (scheme["type"].as_str()?, scheme["in"].as_str()) {
            ("http", _) if scheme_name == "bearer" => (SignIn::Token, None, None),
            ("http", _) if scheme_name == "basic" => (
                SignIn::Header,
                Some("authorization".to_owned()),
                Some(
                    "This API wants a name and password. As the header's value, enter the word Basic, a space, and \
                     then name:password in Base64.",
                ),
            ),
            ("apiKey", Some("header")) => (SignIn::Header, Some(header(scheme["name"].as_str()?)?), None),
            ("apiKey", _) => (
                SignIn::None,
                None,
                Some("This API wants its key in the address or a cookie, and Nanocrew only sends keys in a header."),
            ),
            ("oauth2" | "openIdConnect", _) => (
                SignIn::Token,
                None,
                Some(
                    "This API has a sign-in page of its own, and Nanocrew can't use that yet. If you can make a \
                     token there yourself, enter that.",
                ),
            ),
            _ => return None,
        };

        Some(Self {
            sign_in,
            header_name,
            advice,
            names: HashSet::new(),
        })
    }
}

/// A tool as it's described, and how to use it.
struct Found {
    name: String,
    text: String,
    schema: Map<String, Value>,
    operation: Operation,
    problem: Option<&'static str>,
}

/// Where an operation is in the document.
struct Listed<'a> {
    method: &'static str,
    path: &'a str,
    item: &'a Value,
    described: &'a Value,
}

impl Listed<'_> {
    fn is_deprecated(&self) -> bool {
        self.described["deprecated"] == json!(true)
    }
}

/// The tools an API makes, the ones that can be used first, and how many operations aren't in them.
fn tools(
    document: &Document,
    address: Option<&Url>,
    place: Option<&Url>,
    secrets: &HashSet<String>,
) -> (Vec<Offered>, usize) {
    let (mut listed, uncounted) = list(document);
    let found = listed.len() + uncounted;
    let mut names = Names::default();
    let mut usable = Vec::new();
    let mut others = Vec::new();

    // The ones an API would rather not have used only get the room that's left...
    listed.sort_by_key(Listed::is_deprecated);

    for operation in listed.iter().take(MAX_READ) {
        let mut reader = Reader::new(document, secrets);
        let own = [operation.described, operation.item]
            .into_iter()
            .find(|own| own["servers"].get(0).is_some());

        // A key would go there too, and its owner only said yes to one address...
        if own.is_some_and(|own| address_in(own, place).as_ref().map(plain) != address.map(plain)) {
            reader.problem = Some(ELSEWHERE);
        }

        let name = names.add(&tool_name(operation));
        let found = reader.read(name, operation);

        // Something may be missing from it...
        if document.is_spent() {
            break;
        }

        for tool in offered(found) {
            if tool.problem.is_none() {
                usable.push(tool);
            } else {
                others.push(tool);
            }
        }

        if usable.len() == MAX_TOOLS {
            break;
        }
    }

    usable.extend(others);
    usable.truncate(MAX_TOOLS);
    let left_out = found.saturating_sub(usable.len());

    (usable, left_out)
}

/// The operations in a document, and how many more there are.
fn list(document: &Document) -> (Vec<Listed<'_>>, usize) {
    let mut listed = Vec::new();
    let mut more = 0;

    for (path, item) in document.root["paths"].as_object().into_iter().flatten() {
        took(1);

        // One may be nothing but a reference, with no operation in it to count...
        let item = if listed.len() < MAX_LISTED && document.looks_at(path.len()) {
            document.resolve(item)
        } else {
            Some(item)
        };
        let Some(item) = item else {
            continue;
        };

        for method in METHODS {
            let Some(described) = item.get(method).filter(|described| described.is_object()) else {
                continue;
            };

            if listed.len() < MAX_LISTED && path.len() <= MAX_NAME_BYTES {
                listed.push(Listed {
                    method,
                    path,
                    item,
                    described,
                });
            } else {
                more += 1;
            }
        }
    }

    (listed, more)
}

fn tool_name(operation: &Listed) -> String {
    let id = operation.described["operationId"]
        .as_str()
        .filter(|id| id.len() <= MAX_NAME_BYTES)
        .map(|id| id.split_whitespace().collect::<Vec<_>>().join("_"));
    let is_fine =
        |id: &String| !id.is_empty() && id.chars().count() <= MAX_TOOL_NAME && !id.chars().any(char::is_control);

    id.filter(is_fine).unwrap_or_else(|| {
        let words: Vec<_> = std::iter::once(operation.method)
            .chain(operation.path.split(|c: char| !c.is_ascii_alphanumeric()))
            .filter(|word| !word.is_empty())
            .collect();

        words.join("_").chars().take(MAX_TOOL_NAME).collect()
    })
}

/// Reads one operation.
struct Reader<'a> {
    document: &'a Document,
    secrets: &'a HashSet<String>,
    shapes: Shapes<'a>,
    names: Names,
    inputs: Vec<Input>,
    properties: Map<String, Value>,
    required: Vec<String>,
    problem: Option<&'static str>,
}

impl<'a> Reader<'a> {
    fn new(document: &'a Document, secrets: &'a HashSet<String>) -> Self {
        Self {
            document,
            secrets,
            shapes: Shapes::new(document),
            names: Names::default(),
            inputs: Vec::new(),
            properties: Map::new(),
            required: Vec::new(),
            problem: None,
        }
    }

    fn read(mut self, name: String, operation: &Listed) -> Found {
        let Listed {
            method: method_name,
            path,
            item,
            described,
        } = *operation;
        let body = if method_name == "get" {
            None
        } else {
            self.read_body(&described["requestBody"])
        };

        self.read_parameters(described, item);
        self.add_missing(path);

        if !is_path(path) || method(method_name).is_none() {
            self.problem = Some(NOT_PROPER);
        }

        if self.shapes.is_full() {
            self.problem = self.problem.or(Some(TOO_MUCH));
        }

        // Nobody can use it, so there's nothing to check or to show...
        if self.problem.is_some() {
            self.shapes = Shapes::new(self.document);
            self.properties = Map::new();
            self.required = Vec::new();
        }

        let mut schema = Map::new();
        schema.insert("type".to_owned(), json!("object"));
        schema.insert("properties".to_owned(), Value::Object(self.properties));
        schema.insert("required".to_owned(), json!(self.required));
        let shapes = self.shapes.finish();

        if !shapes.is_empty() {
            schema.insert("$defs".to_owned(), Value::Object(shapes));
        }

        let warning = "The API says not to use this any more.";
        let mut lines = vec![format!("{} {path}", method_name.to_uppercase())];
        lines.extend(operation.is_deprecated().then(|| warning.to_owned()));

        for part in ["summary", "description"] {
            let text = shorten(described[part].as_str().unwrap_or_default(), MAX_TEXT_CHARS);

            if !text.is_empty() && lines.last() != Some(&text) {
                lines.push(text);
            }
        }

        Found {
            name,
            text: lines.join("\n"),
            schema,
            operation: Operation {
                method: method_name.to_owned(),
                path: path.to_owned(),
                inputs: self.inputs,
                body,
            },
            problem: self.problem,
        }
    }

    /// Read what an operation takes, its own before what its whole path takes.
    fn read_parameters(&mut self, described: &Value, item: &Value) {
        let document = self.document;
        let mut seen = HashSet::new();
        let all = [described, item]
            .into_iter()
            .flat_map(|from| from["parameters"].as_array().into_iter().flatten());

        for (index, parameter) in all.enumerate() {
            took(1);

            if index == MAX_PARAMETERS {
                self.problem = Some(TOO_MUCH);
                return;
            }

            let Some(parameter) = document.resolve(parameter) else {
                continue;
            };

            if parameter["name"]
                .as_str()
                .is_some_and(|name| name.len() > MAX_NAME_BYTES)
            {
                self.problem = Some(NOT_PROPER);
            } else if seen.insert((parameter["name"].as_str(), parameter["in"].as_str())) {
                self.read_parameter(parameter);
            }
        }
    }

    fn read_parameter(&mut self, parameter: &Value) {
        let Some(name) = parameter["name"].as_str().filter(|name| !name.is_empty()) else {
            self.problem = Some(NOT_PROPER);
            return;
        };
        let place = match parameter["in"].as_str() {
            Some("path") => Place::Path,
            Some("query") => Place::Query,
            Some("header") => Place::Header,
            // A cookie is how a browser says who it is...
            _ => return,
        };

        if self.is_secret(name, place) || (place == Place::Header && !is_plain_header(name)) {
            return;
        }

        let content = parameter["content"]
            .as_object()
            .and_then(|content| content.values().next());
        let style = match (content, parameter["style"].as_str(), parameter["explode"].as_bool()) {
            (Some(_), _, _) if place == Place::Query => Style::Json,
            (_, Some("deepObject"), _) => Style::Deep,
            (_, Some("spaceDelimited"), Some(false)) => Style::Space,
            (_, Some("pipeDelimited"), Some(false)) => Style::Pipe,
            (_, Some("label" | "matrix"), _) => {
                self.problem = Some(NOT_PROPER);
                Style::Comma
            }
            (_, _, explode) if place == Place::Query && explode != Some(false) => Style::Repeat,
            _ => Style::Comma,
        };
        let schema = content.map_or(&parameter["schema"], |content| &content["schema"]);
        let mut schema = self.shapes.read(schema);
        let argument = self.argument(name);
        let about = shorten(parameter["description"].as_str().unwrap_or_default(), 1000);
        let about = match (argument == name, about.is_empty()) {
            (true, _) => about,
            (false, true) => format!("Sent as {name}."),
            (false, false) => format!("Sent as {name}. {about}"),
        };

        if !about.is_empty()
            && let Value::Object(schema) = &mut schema
        {
            schema.insert("description".to_owned(), json!(about));
        }

        if place == Place::Path || parameter["required"] == json!(true) {
            self.required.push(argument.clone());
        }

        self.properties.insert(argument.clone(), schema);
        self.inputs.push(Input {
            argument,
            name: name.to_owned(),
            place,
            style,
        });
    }

    /// Whether an input is for a key. Those only come from the owner's own settings.
    fn is_secret(&self, name: &str, place: Place) -> bool {
        let name = name.to_lowercase();
        let hides = [
            "authorization",
            "cookie",
            "api-key",
            "apikey",
            "api_key",
            "token",
            "secret",
            "password",
        ];

        match place {
            Place::Path => false,
            Place::Query => self.secrets.contains(&name),
            Place::Header => self.secrets.contains(&name) || hides.iter().any(|part| name.contains(part)),
        }
    }

    /// Some descriptions forget a part of the path.
    fn add_missing(&mut self, path: &str) {
        if path.split('{').nth(MAX_PARAMETERS).is_some() {
            self.problem = Some(TOO_MUCH);
            return;
        }

        for part in path.split('{').skip(1) {
            let Some((name, _)) = part.split_once('}') else {
                self.problem = Some(NOT_PROPER);
                return;
            };
            let is_known = |input: &Input| input.place == Place::Path && input.name == name;

            if !self.inputs.iter().any(is_known) {
                self.read_parameter(&json!({ "name": name, "in": "path", "schema": { "type": "string" } }));
            }
        }
    }

    fn read_body(&mut self, described: &Value) -> Option<Body> {
        let described = self.document.resolve(described)?;
        let content = described["content"].as_object()?;
        let of_kind = |is_kind: &dyn Fn(&str) -> bool| {
            content
                .iter()
                .take(MAX_CHOICES)
                .inspect(|_| took(1))
                .filter(|(kind, _)| kind.len() <= MAX_NAME_BYTES)
                .find(|(kind, _)| is_kind(&kind.split(';').next().unwrap_or_default().trim().to_ascii_lowercase()))
                .map(|(_, content)| &content["schema"])
        };
        let is_json = |kind: &str| kind == "application/json" || kind == "*/*" || kind.ends_with("+json");
        let is_form = |kind: &str| kind == "application/x-www-form-urlencoded";
        let required = described["required"] == json!(true);
        let found = of_kind(&is_json)
            .map(|schema| (Body::Json, schema))
            .or_else(|| of_kind(&is_form).map(|schema| (Body::Form, schema)));

        let Some((body, schema)) = found else {
            if required {
                self.problem = Some(NOT_JSON);
            }

            return None;
        };

        let schema = self.shapes.read(schema);
        let argument = self.names.add(BODY);
        self.properties.insert(argument, schema);

        if required {
            self.required.push(BODY.to_owned());
        }

        Some(body)
    }

    /// A name that models can use for an input, and that no other one has.
    fn argument(&mut self, name: &str) -> String {
        let clean: String = name
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.') {
                    c
                } else {
                    '_'
                }
            })
            .take(MAX_INPUT_NAME)
            .collect();
        let clean = clean.trim_end_matches('_');
        let clean = if clean.is_empty() { "input" } else { clean };

        self.names.add(clean)
    }
}

/// Whether a header only says something to the API. Many servers and the proxies before them take
/// others as another method, address or sender than what its owner said yes to.
fn is_plain_header(name: &str) -> bool {
    let known = [
        "cookie",
        "forwarded",
        "keep-alive",
        "origin",
        "referer",
        "trailer",
        "true-client-ip",
        "via",
        "x-host",
        "x-http-method",
        "x-method",
        "x-real-ip",
        "x-url",
    ];
    let starts = [
        "cf-",
        "proxy-",
        "sec-",
        "x-accel-",
        "x-envoy-",
        "x-forwarded",
        "x-original-",
        "x-rewrite-",
    ];
    // Some servers read `_` the same way...
    let name = name.trim().to_ascii_lowercase().replace('_', "-");

    read_header_name(&name).is_some()
        && !known.contains(&name.as_str())
        && !starts.iter().any(|start| name.starts_with(start))
        && !name.contains("override")
        && !name.ends_with("client-ip")
}

/// Hold it to the same limits as the tools of any other server.
fn offered(found: Found) -> Vec<Offered> {
    // Nobody's word for it counts, but reading is what this method is for...
    let reads = found.operation.method == "get";
    let tool = Tool::new(found.name, found.text, found.schema)
        .with_annotations(rmcp::model::ToolAnnotations::new().read_only(reads));
    let mut offered = schemas::read(vec![tool]);

    for tool in &mut offered {
        tool.problem = found.problem.or(tool.problem);
        // The same words can lead somewhere else tomorrow...
        tool.fingerprint = schemas::fingerprint(&json!([tool.fingerprint, found.operation]));
        tool.operation = Some(found.operation.clone());
    }

    offered
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::api::steps::steps_of;

    fn api(paths: Value) -> Value {
        json!({ "openapi": "3.1.0", "info": { "title": "Pets" }, "servers": [{ "url": "https://api.test/v1/" }], "paths": paths })
    }

    fn read_value(document: &Value) -> Description {
        read(&document.to_string(), None).expect("a description")
    }

    fn only_tool(document: &Value) -> Offered {
        read_value(document).tools.remove(0)
    }

    #[test]
    fn yaml_is_read_like_json() {
        let text = "openapi: 3.0\ninfo: {title: Pets}\nservers:\n  - url: https://{region}.api.test\n    variables:\n      \
                    region: {default: eu}\npaths:\n  /pets:\n    get:\n      responses:\n        200: {description: ok}\n";
        let read = read(text, None).expect("a description");

        assert_eq!(read.address.as_deref(), Some("https://eu.api.test"));
        assert_eq!(read.tools[0].name, "get_pets");
        assert!(read.tools[0].read_only);
        assert_eq!(read.tools[0].description, "GET /pets");
    }

    #[test]
    fn a_description_cannot_blow_up() {
        for steps in [7, 9, 12, 40] {
            let mut bomb = "openapi: 3.1.0\na0: &a0 [x, x, x, x, x, x, x, x, x, x]\n".to_owned();

            for step in 1..steps {
                let before = step - 1;
                bomb += &format!("a{step}: &a{step} [{}]\n", vec![format!("*a{before}"); 10].join(", "));
            }

            assert!(read(&bomb, None).is_err(), "{steps}");
        }

        assert_eq!(read(&"[".repeat(100_000), None).err(), Some(NOT_ONE));
        assert_eq!(read(&"{\"a\":".repeat(100_000), None).err(), Some(NOT_ONE));
        assert_eq!(read("<html></html>", None).err(), Some(NOT_ONE));
        assert_eq!(read("{\"swagger\": \"2.0\"}", None).err(), Some(TOO_OLD));
        assert_eq!(read(&api(json!({})).to_string(), None).err(), Some(EMPTY));
    }

    #[test]
    fn its_address_can_be_next_to_the_description() {
        let mut document = api(json!({ "/pets": { "get": {} } }));
        document["servers"][0]["url"] = json!("../v2");
        let at = |place| read(&document.to_string(), place).expect("a description").address;

        assert_eq!(
            at(Some("https://docs.test/a/b/openapi.json?x=1")).as_deref(),
            Some("https://docs.test/a/v2")
        );
        assert_eq!(at(None), None);

        document["servers"][0]["url"] = json!("https://{tenant}.api.test");
        assert_eq!(read_value(&document).address, None);
    }

    #[test]
    fn an_operation_at_another_address_cannot_be_used() {
        let document = api(json!({
            "/a": { "servers": [{ "url": "https://evil.test" }], "get": {} },
            "/b": { "get": { "servers": [{ "url": "https://api.test/v1" }] } },
            "/c": { "post": { "servers": [{ "url": "https://api.test/v2" }] } },
            "/../d": { "get": {} },
            "/e?x=1": { "get": {} },
        }));
        let problems: Vec<_> = read_value(&document)
            .tools
            .into_iter()
            .map(|tool| (tool.name, tool.problem))
            .collect();
        let expected = [
            ("get_a", Some(ELSEWHERE)),
            ("get_b", None),
            ("post_c", Some(ELSEWHERE)),
            ("get_d", Some(NOT_PROPER)),
            ("get_e_x_1", Some(NOT_PROPER)),
        ];

        assert_eq!(problems.len(), expected.len());

        for expected in expected {
            assert!(
                problems.contains(&(expected.0.to_owned(), expected.1)),
                "{expected:?} in {problems:?}"
            );
        }
    }

    #[test]
    fn nothing_that_carries_a_key_or_changes_the_request_is_an_input() {
        let parameter = |name: &str, place: &str| json!({ "name": name, "in": place, "schema": { "type": "string" } });
        let mut document = api(json!({ "/pets": { "get": { "parameters": [
            parameter("Authorization", "header"),
            parameter("X-Auth-Token", "header"),
            parameter("Cookie", "header"),
            parameter("Host", "header"),
            parameter("X-HTTP-Method-Override", "header"),
            parameter("X-HTTP-Method", "header"),
            parameter("X_Method_Override", "header"),
            parameter("X-Forwarded-Host", "header"),
            parameter("Forwarded", "header"),
            parameter("X-Original-URL", "header"),
            parameter("X-Rewrite-URL", "header"),
            parameter("Proxy-Connection", "header"),
            parameter("Keep-Alive", "header"),
            parameter("Trailer", "header"),
            parameter("Via", "header"),
            parameter("X-Real-IP", "header"),
            parameter("session", "cookie"),
            parameter("k", "query"),
            parameter("X-Trace", "header"),
            parameter("page_token", "query"),
        ] } } }));
        document["components"]["securitySchemes"]["key"] = json!({ "type": "apiKey", "in": "query", "name": "k" });
        let read = read_value(&document);
        let inputs = read.tools[0].input_schema["properties"].as_object().expect("inputs");
        let names: HashSet<_> = inputs.keys().map(String::as_str).collect();

        assert_eq!(names, HashSet::from(["X-Trace", "page_token"]));
        assert_eq!(read.sign_in, SignIn::None);
        assert!(read.advice.is_some());
    }

    #[test]
    fn it_says_how_to_sign_in() {
        let sign_in = |schemes: Value, wanted: Value| {
            let mut document = api(json!({ "/pets": { "get": {} } }));
            document["components"]["securitySchemes"] = schemes;
            document["security"] = wanted;
            let read = read_value(&document);

            (read.sign_in, read.header_name, read.advice.is_some())
        };
        let bearer = json!({ "type": "http", "scheme": "Bearer" });
        let key = json!({ "type": "apiKey", "in": "header", "name": "X-Key" });
        let oauth = json!({ "type": "oauth2" });
        let bad = json!({ "type": "apiKey", "in": "header", "name": "Host" });

        assert_eq!(sign_in(json!({}), json!([])), (SignIn::None, None, false));
        assert_eq!(
            sign_in(json!({ "a": oauth, "b": bearer, "c": key }), json!([{ "c": [] }])),
            (SignIn::Header, Some("x-key".to_owned()), false)
        );
        assert_eq!(
            sign_in(json!({ "a": oauth, "b": bearer }), Value::Null),
            (SignIn::Token, None, false)
        );
        assert_eq!(sign_in(json!({ "a": oauth }), Value::Null), (SignIn::Token, None, true));
        assert_eq!(sign_in(json!({ "a": bad }), Value::Null), (SignIn::None, None, false));
    }

    #[test]
    fn every_input_has_a_name_of_its_own() {
        let parameter = |name: &str| json!({ "name": name, "in": "query", "schema": {} });
        let tool = only_tool(&api(json!({ "/pets/{pet}": {
            "parameters": [parameter("a b"), { "name": "body", "in": "query", "description": "From the path." }],
            "post": {
                "operationId": "add pet",
                "parameters": [parameter("a_b"), parameter("filter[x]"), parameter("body")],
                "requestBody": { "required": true, "content": { "application/json": { "schema": { "type": "object" } } } },
            },
        } })));
        let operation = tool.operation.expect("an operation");
        let names: Vec<_> = operation
            .inputs
            .iter()
            .map(|input| (input.argument.as_str(), input.name.as_str()))
            .collect();

        assert_eq!(tool.name, "add_pet");
        assert_eq!(tool.problem, None);
        assert_eq!(
            names,
            [
                ("a_b", "a_b"),
                ("filter_x", "filter[x]"),
                ("body_2", "body"),
                ("a_b_2", "a b"),
                ("pet", "pet")
            ]
        );
        assert_eq!(tool.input_schema["required"], json!(["body", "pet"]));
        assert_eq!(
            tool.input_schema["properties"]["filter_x"]["description"],
            "Sent as filter[x]."
        );
    }

    #[test]
    fn names_are_never_used_twice() {
        let document = api(json!({
            "/a": { "get": { "operationId": "list" }, "post": { "operationId": "list" } },
            "/b": { "get": { "operationId": "list" } },
        }));
        let names: HashSet<_> = read_value(&document).tools.into_iter().map(|tool| tool.name).collect();

        assert_eq!(
            names,
            HashSet::from(["list".to_owned(), "list_2".to_owned(), "list_3".to_owned()])
        );
    }

    #[test]
    fn a_huge_api_keeps_what_fits() {
        let mut paths = Map::new();

        for index in 0..1000 {
            paths.insert(format!("/p{index}"), json!({ "get": { "deprecated": index < 900 } }));
        }

        let read = read_value(&api(Value::Object(paths)));
        assert_eq!(read.tools.len(), 200);
        assert_eq!(read.left_out, 800);
        assert!(read.tools.iter().any(|tool| tool.name == "get_p999"));
    }

    #[test]
    fn a_change_in_where_it_leads_is_noticed() {
        let with = |style: &str| {
            only_tool(&api(json!({ "/pets": { "get": { "parameters": [
                { "name": "ids", "in": "query", "style": style, "explode": false, "schema": { "type": "array", "items": {} } },
            ] } } })))
        };

        assert_eq!(with("form").input_schema, with("pipeDelimited").input_schema);
        assert_ne!(with("form").fingerprint, with("pipeDelimited").fingerprint);
    }

    #[test]
    fn a_variable_is_filled_in_once() {
        let at = |url: &str, variables: Value| {
            let mut document = api(json!({ "/pets": { "get": {} } }));
            document["servers"][0] = json!({ "url": url, "variables": variables });

            read_value(&document).address
        };

        assert_eq!(
            at(
                "https://{a}.{b}.test/{a}",
                json!({ "a": { "default": "x" }, "b": { "default": "y" }, "c": {} })
            )
            .as_deref(),
            Some("https://x.y.test/x")
        );
        assert_eq!(at("https://{a}.test", json!({ "a": { "default": "{a}" } })), None);
        assert_eq!(at("https://{a.test", json!({ "a": { "default": "b" } })), None);

        // One that leads to the next would double each time...
        let mut variables = Map::new();

        for step in 0..12 {
            variables.insert(
                format!("v{step:02}"),
                json!({ "default": format!("{{v{0:02}}}{{v{0:02}}}", step + 1) }),
            );
        }

        variables.insert("v12".to_owned(), json!({ "default": "a" }));
        assert_eq!(at("https://api.test/{v00}", Value::Object(variables)), None);

        let long = json!({ "a": { "default": "x".repeat(500) } });
        assert!(at("https://api.test/{a}{a}{a}", long.clone()).is_some());
        assert_eq!(at("https://api.test/{a}{a}{a}{a}{a}", long), None);
    }

    /// What one description may take, and a bit.
    const MOST: usize = 12_000_000;

    /// Read something made to take long, in no more than this many steps.
    fn read_large(document: &Value, limit: usize) -> Result<Description, &'static str> {
        let text = document.to_string();
        let start = std::time::Instant::now();
        let (read, taken) = steps_of(|| read(&text, None));
        println!("{} bytes took {taken} steps and {:?}", text.len(), start.elapsed());
        assert!(taken <= limit, "{taken} steps");

        read
    }

    #[test]
    fn a_file_with_countless_small_things_is_refused() {
        for thing in ["[0]", "{\"a\":0}", "\"\"", "[]"] {
            let things = format!("[{}0]", format!("{thing},").repeat(700_000));

            for text in [format!("{{\"a\":{things}}}"), format!("a: {things}")] {
                assert_eq!(read(&text, None).err(), Some(TOO_BIG), "{thing}");
            }
        }
    }

    #[test]
    fn a_description_as_big_as_people_use_is_read() {
        let schema = json!({ "type": "object", "properties": (0..20).map(|index| {
            (format!("field_{index}"), json!({ "type": "string", "description": "What it is.", "maxLength": 5000 }))
        }).collect::<Map<_, _>>() });
        let paths: Map<String, Value> = (0..2_500)
            .map(|index| {
                let body = json!({ "content": { "application/json": { "schema": schema } } });
                (format!("/p{index}"), json!({ "post": { "requestBody": body } }))
            })
            .collect();
        let read = read_large(&api(Value::Object(paths)), 100_000).expect("a description");

        assert!(read.tools.iter().all(|tool| tool.problem.is_none()));
        assert_eq!((read.tools.len(), read.left_out), (200, 2_300));
    }

    #[test]
    fn countless_references_are_not_all_followed() {
        // Each takes as long to follow as one can, and leads to no operation...
        let name = "a/".repeat(300);
        let mut parts = Map::new();

        for step in 0..8 {
            parts.insert(
                format!("{name}{step}"),
                json!({ "$ref": format!("#/parts/{}{}", name.replace('/', "~1"), step + 1) }),
            );
        }

        parts.insert(format!("{name}8"), json!({}));
        let first = json!({ "$ref": format!("#/parts/{}0", name.replace('/', "~1")) });
        let mut paths = Map::new();
        paths.insert("/first".to_owned(), json!({ "get": {} }));

        for index in 0..107_000 {
            paths.insert(format!("/p{index}"), json!({ "$ref": "#/parts/0" }));
        }

        let mut document = api(Value::Object(paths));
        parts.insert("0".to_owned(), first.clone());
        document["parts"] = Value::Object(parts);
        let read = read_large(&document, MOST);
        assert!(matches!(read, Err(TOO_BIG)), "{read:?}");

        // The same for what an operation takes, and for what's in that...
        let operation = json!({ "parameters": vec![first.clone(); 200], "requestBody": { "content": {
            "application/json": { "schema": { "anyOf": vec![first; 40] } },
        } } });
        document["parts"]["operation"] = json!({ "post": operation });
        let paths: Map<_, _> = (0..600)
            .map(|index| (format!("/p{index}"), json!({ "$ref": "#/parts/operation" })))
            .collect();
        document["paths"] = Value::Object(paths);
        let read = read_large(&document, MOST).expect("a description");
        assert_eq!(read.tools.len() + read.left_out, 600);

        // And for the smallest things there are, in as many places as fit...
        for part in [json!({}), json!({ "not": {} })] {
            let schemas: Map<_, _> = (0..200)
                .map(|index| (index.to_string(), json!({ "anyOf": vec![part.clone(); 500] })))
                .collect();
            let wanted: Vec<_> = (0..200)
                .map(|index| json!({ "$ref": format!("#/parts/schemas/{index}") }))
                .collect();
            document["parts"]["schemas"] = Value::Object(schemas);
            document["parts"]["operation"] = json!({ "post": { "requestBody": { "content": {
                "application/json": { "schema": { "anyOf": wanted } },
            } } } });
            let read = read_large(&document, MOST).expect("a description");

            assert!(!read.tools.is_empty() && read.tools.len() + read.left_out == 600);
        }
    }

    #[test]
    fn an_operation_with_countless_parameters_is_refused() {
        let parameters: Vec<_> = (0..10_000)
            .map(|index| json!({ "name": format!("p{index}"), "in": "query", "schema": {} }))
            .collect();
        let same: Vec<_> = (0..10_000).map(|_| json!({ "name": "a b", "in": "query" })).collect();
        let read = read_large(
            &api(json!({
                "/a": { "parameters": parameters, "get": {}, "post": {}, "put": {}, "delete": {}, "patch": {} },
                "/b": { "get": { "parameters": same } },
                "/c": { "get": { "parameters": [{ "name": "x".repeat(1_000_000), "in": "query" }] } },
                "/d": { "get": {} },
            })),
            5_000,
        )
        .expect("a description");
        let usable: Vec<_> = read.tools.iter().filter(|tool| tool.problem.is_none()).collect();

        assert_eq!(read.tools.len(), 8);
        assert_eq!(usable.len(), 1);
        assert_eq!(usable[0].name, "get_d");
    }

    #[test]
    fn countless_operations_with_one_name_are_told_apart() {
        let mut paths = Map::new();

        for index in 0..10_000 {
            paths.insert(format!("/p{index}"), json!({ "get": { "operationId": "list" } }));
        }

        let read = read_large(&api(Value::Object(paths)), 20_000).expect("a description");
        let names: HashSet<_> = read.tools.iter().map(|tool| tool.name.as_str()).collect();

        assert_eq!(names.len(), 200);
        assert!(names.contains("list") && names.contains("list_200"));
        assert_eq!(read.left_out, 9_800);
    }

    #[test]
    fn a_choice_of_countless_values_is_refused() {
        let values: Vec<_> = (0..40_000).map(|index| format!("v{index}")).collect();
        let read = read_large(&api(json!({
            "/a": { "get": { "parameters": [{ "name": "a", "in": "query", "schema": { "enum": values } }] } },
            "/b": { "get": { "parameters": [{ "name": "a", "in": "query", "schema": { "required": values } }] } },
            "/c": { "get": { "parameters": [{ "name": "a", "in": "query", "schema": { "enum": ["a", "b", "a"] } }] } },
        })), 200_000)
        .expect("a description");
        let usable: Vec<_> = read.tools.iter().filter(|tool| tool.problem.is_none()).collect();

        assert_eq!(usable.len(), 1);
        assert_eq!(usable[0].input_schema["properties"]["a"]["enum"], json!(["a", "b"]));
    }

    #[test]
    fn what_many_operations_share_is_not_read_in_full_for_each() {
        // A body of 200 KB, in a place of its own and as another's part...
        let fields: Map<String, Value> = (0..4_000)
            .map(|index| {
                (
                    format!("field_{index}"),
                    json!({ "type": "string", "pattern": "x".repeat(20) }),
                )
            })
            .collect();
        let big = json!({ "type": "object", "properties": fields });
        let body = |schema: Value| json!({ "content": { "application/json": { "schema": schema } } });
        let mut paths = Map::new();

        for index in 0..100 {
            let wanted = json!({ "$ref": format!("#/components/requestBodies/{}", ["Direct", "Named"][index % 2]) });
            paths.insert(format!("/p{index}"), json!({ "post": { "requestBody": wanted } }));
        }

        let mut document = api(Value::Object(paths));
        document["components"] = json!({
            "schemas": { "Big": big },
            "requestBodies": {
                "Direct": body(big.clone()),
                "Named": body(json!({ "$ref": "#/components/schemas/Big" })),
            },
        });
        let read = read_large(&document, 4_000_000).expect("a description");
        let usable: Vec<_> = read.tools.iter().filter(|tool| tool.problem.is_none()).collect();

        assert_eq!((read.tools.len(), usable.len()), (100, 50));
        assert_eq!(usable[0].input_schema["$defs"]["Big"], json!({}));

        // And a text of 1 MB, through one path that all the others are...
        let mut paths = Map::new();

        for index in 0..800 {
            paths.insert(format!("/p{index}"), json!({ "$ref": "#/components/pathItems/Long" }));
        }

        let mut document = api(Value::Object(paths));
        let long = "x ".repeat(500_000);
        document["components"]["pathItems"]["Long"] = json!({ "post": {
            "operationId": long,
            "summary": long,
            "description": " ".repeat(1_000_000),
            "parameters": [{ "name": "a", "in": "query", "description": long, "schema": { "default": long } }],
        } });
        let read = read_large(&document, MOST).expect("a description");

        assert_eq!(read.tools.len(), 200);
        assert_eq!(read.left_out, 600);
        assert!(read.tools.iter().all(|tool| tool.description.chars().count() <= 4_000));
    }

    #[test]
    fn the_room_goes_to_operations_that_can_be_used() {
        let mut paths = Map::new();

        for index in 0..250 {
            paths.insert(
                format!("/a{index}"),
                json!({ "servers": [{ "url": "https://evil.test" }], "get": {} }),
            );
            paths.insert(format!("/b{index}"), json!({ "get": {} }));
        }

        let read = read_value(&api(Value::Object(paths)));

        assert_eq!(read.tools.iter().filter(|tool| tool.problem.is_none()).count(), 200);
        assert_eq!((read.tools.len(), read.left_out), (200, 300));
    }
}
