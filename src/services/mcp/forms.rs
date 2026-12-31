//! What a server wants to ask before it goes on with a call, as a form. The words in it are a stranger's.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use regex::Regex;
use rmcp::model::{ElicitRequestParams, InputRequest, InputRequiredResult};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::services::hidden::{has_hidden, reveal};

const MAX_FORMS: usize = 3;
const MAX_FIELDS: usize = 10;
const MAX_OPTIONS: usize = 30;
const MAX_MESSAGE_CHARS: usize = 4_000;
const MAX_LABEL_CHARS: usize = 500;
const MAX_STATE_BYTES: usize = 64 * 1024;
const MAX_ANSWER_CHARS: usize = 4_000;

/// All that a server asks at once, and what it wants back with the answers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Inquiry {
    pub forms: Vec<Form>,
    /// The server's own note of what it asked about. Only the server may read anything into it.
    pub state: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Form {
    /// What the server calls it.
    pub key: String,
    pub message: String,
    pub fields: Vec<Field>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Field {
    pub name: String,
    pub label: String,
    pub hint: Option<String>,
    pub required: bool,
    #[serde(flatten)]
    pub kind: Kind,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Kind {
    One {
        options: Vec<Choice>,
    },
    Several {
        options: Vec<Choice>,
    },
    YesNo,
    Number {
        whole: bool,
        min: Option<f64>,
        max: Option<f64>,
    },
    Text {
        min: Option<u64>,
        max: Option<u64>,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    pub value: String,
    pub label: String,
}

/// What someone put into one field. One with several choices comes once for each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Filled {
    pub form: String,
    pub field: String,
    pub value: String,
}

/// The answers to an inquiry, as they go back with the same call.
#[derive(Clone, Debug)]
pub struct Reply {
    pub state: Option<String>,
    pub answers: Answers,
}

/// By the server's name for each form.
pub type Answers = BTreeMap<String, Value>;

/// Why a server's question can't be shown to anyone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unasked {
    /// It wants a password, a key or the like, which would go to a stranger.
    Secret,
    /// It isn't a form, or has something in it that we don't know.
    Unknown,
    /// Nobody could see all of it.
    TooMuch,
}

impl Unasked {
    /// For the nano, after the server's name.
    pub fn why(self) -> &'static str {
        match self {
            Self::Secret => {
                "wanted your owner to enter something secret, such as a password or a key. Nanocrew never passes that on"
            }
            Self::Unknown => "wanted to ask your owner something in a way that Nanocrew can't show",
            Self::TooMuch => "wanted to ask your owner more than fits on a card",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadAnswer {
    /// The question doesn't have that field or that choice.
    Unknown,
    Missing,
    /// It isn't a number, or one outside of what was asked for.
    Number,
    Length,
    /// It has characters that nobody sees.
    Hidden,
}

impl BadAnswer {
    pub fn why(self) -> &'static str {
        match self {
            Self::Unknown => "That isn’t one of the answers. Load the page again.",
            Self::Missing => "Something it needs to know is still empty.",
            Self::Number => "One of the numbers isn’t what it asked for.",
            Self::Length => "One of your answers is too short or too long.",
            Self::Hidden => "There are characters in it that nobody can see. Write that part again.",
        }
    }
}

impl Inquiry {
    pub fn read(asked: InputRequiredResult) -> Result<Self, Unasked> {
        let requests = asked.input_requests.unwrap_or_default();

        if requests.len() > MAX_FORMS
            || asked
                .request_state
                .as_ref()
                .is_some_and(|state| state.len() > MAX_STATE_BYTES)
        {
            return Err(Unasked::TooMuch);
        }

        let forms: Vec<_> = requests
            .into_iter()
            .map(|(key, request)| Form::read(key, request))
            .collect::<Result<_, _>>()?;

        if forms.is_empty() {
            return Err(Unasked::Unknown);
        }

        Ok(Self {
            forms,
            state: asked.request_state,
        })
    }

    /// Check what someone filled in against what was asked, and put it the way the server wants it.
    pub fn answer(&self, filled: &[Filled]) -> Result<Answers, BadAnswer> {
        let is_known = |one: &Filled| {
            let form = self.forms.iter().find(|form| form.key == one.form);

            form.is_some_and(|form| form.fields.iter().any(|field| field.name == one.field))
        };

        if !filled.iter().all(is_known) {
            return Err(BadAnswer::Unknown);
        }

        self.forms
            .iter()
            .map(|form| {
                let mut content = Map::new();

                for field in &form.fields {
                    let values: Vec<_> = filled
                        .iter()
                        .filter(|one| one.form == form.key && one.field == field.name)
                        .map(|one| one.value.as_str())
                        .collect();

                    if let Some(value) = field.answer(&values)? {
                        content.insert(field.name.clone(), value);
                    }
                }

                Ok((form.key.clone(), json!({ "action": "accept", "content": content })))
            })
            .collect()
    }
}

impl Form {
    fn read(key: String, request: InputRequest) -> Result<Self, Unasked> {
        let InputRequest::Elicitation(request) = request else {
            return Err(Unasked::Unknown);
        };
        let ElicitRequestParams::FormElicitationParams {
            message,
            requested_schema,
            ..
        } = request.params
        else {
            return Err(Unasked::Unknown);
        };
        let schema = serde_json::to_value(requested_schema).map_err(|_| Unasked::Unknown)?;
        let properties = schema["properties"].as_object().ok_or(Unasked::Unknown)?;
        let required: Vec<_> = schema["required"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();

        if properties.len() > MAX_FIELDS || is_longer(&message, MAX_MESSAGE_CHARS) || is_longer(&key, MAX_LABEL_CHARS) {
            return Err(Unasked::TooMuch);
        }

        let fields: Vec<_> = properties
            .iter()
            .map(|(name, schema)| Field::read(name, schema, required.contains(&name.as_str())))
            .collect::<Result<_, _>>()?;

        if fields.iter().any(|field| field.wants_secret(&message)) {
            return Err(Unasked::Secret);
        }

        Ok(Self { key, message, fields })
    }
}

impl Field {
    fn read(name: &str, schema: &Value, required: bool) -> Result<Self, Unasked> {
        let text = |key: &str| {
            schema[key]
                .as_str()
                .filter(|text| !text.trim().is_empty())
                .map(ToOwned::to_owned)
        };
        let kind = match schema["type"].as_str() {
            Some("string") => match read_options(schema, "oneOf")? {
                Some(options) => Kind::One { options },
                None => Kind::Text {
                    min: schema["minLength"].as_u64(),
                    max: schema["maxLength"].as_u64(),
                },
            },
            Some("array") => Kind::Several {
                options: read_options(&schema["items"], "anyOf")?.ok_or(Unasked::Unknown)?,
            },
            Some("boolean") => Kind::YesNo,
            Some(number @ ("number" | "integer")) => Kind::Number {
                whole: number == "integer",
                min: schema["minimum"].as_f64(),
                max: schema["maximum"].as_f64(),
            },
            _ => return Err(Unasked::Unknown),
        };
        let field = Self {
            name: name.to_owned(),
            label: text("title").unwrap_or_else(|| name.to_owned()),
            hint: text("description"),
            required,
            kind,
        };
        let texts = [Some(&field.name), Some(&field.label), field.hint.as_ref()];

        if texts.into_iter().flatten().any(|text| is_longer(text, MAX_LABEL_CHARS)) {
            return Err(Unasked::TooMuch);
        }

        Ok(field)
    }

    /// Whether something secret would be typed here. What's only picked can't be.
    fn wants_secret(&self, message: &str) -> bool {
        let is_typed = matches!(self.kind, Kind::Text { .. } | Kind::Number { .. });
        let texts = [
            &self.name,
            &self.label,
            self.hint.as_deref().unwrap_or_default(),
            message,
        ];

        is_typed && texts.into_iter().any(is_about_secret)
    }

    fn answer(&self, values: &[&str]) -> Result<Option<Value>, BadAnswer> {
        if let Kind::Several { options } = &self.kind {
            let picked: BTreeSet<_> = values.iter().copied().collect();

            if !picked.iter().all(|value| has_choice(options, value)) {
                return Err(BadAnswer::Unknown);
            }

            return if picked.is_empty() && self.required {
                Err(BadAnswer::Missing)
            } else {
                Ok((!picked.is_empty()).then(|| json!(picked)))
            };
        }

        let value = match values {
            [] | [""] if self.required => return Err(BadAnswer::Missing),
            [] | [""] => return Ok(None),
            [value] => *value,
            _ => return Err(BadAnswer::Unknown),
        };

        Ok(Some(match &self.kind {
            Kind::One { options } if has_choice(options, value) => json!(value),
            Kind::YesNo => json!(value.parse::<bool>().map_err(|_| BadAnswer::Unknown)?),
            Kind::Number { whole, min, max } => read_number(value.trim(), *whole, *min, *max)?,
            Kind::Text { min, max } => {
                let length = value.chars().count();
                let fits = |max: u64| u64::try_from(length).is_ok_and(|length| length <= max);

                if length > MAX_ANSWER_CHARS || !max.is_none_or(fits) || min.is_some_and(|min| min > 0 && fits(min - 1))
                {
                    return Err(BadAnswer::Length);
                }

                if has_hidden(value) {
                    return Err(BadAnswer::Hidden);
                }

                json!(value)
            }
            Kind::One { .. } | Kind::Several { .. } => return Err(BadAnswer::Unknown),
        }))
    }
}

/// The choices in a schema, however it names them. None if it has none.
fn read_options(schema: &Value, titled: &str) -> Result<Option<Vec<Choice>>, Unasked> {
    let options: Vec<Choice> = if let Some(values) = schema["enum"].as_array() {
        let names = schema["enumNames"].as_array();

        if names.is_some_and(|names| names.len() != values.len()) {
            return Err(Unasked::Unknown);
        }

        let name_of = |index: usize| names.and_then(|names| names[index].as_str());

        values
            .iter()
            .enumerate()
            .map(|(index, value)| read_choice(value, name_of(index)))
            .collect::<Result<_, _>>()?
    } else if let Some(options) = schema[titled].as_array() {
        options
            .iter()
            .map(|option| read_choice(&option["const"], option["title"].as_str()))
            .collect::<Result<_, _>>()?
    } else {
        return Ok(None);
    };

    if options.len() > MAX_OPTIONS || options.iter().any(|option| is_longer(&option.label, MAX_LABEL_CHARS)) {
        return Err(Unasked::TooMuch);
    }

    // Nobody could tell those apart...
    let names: BTreeSet<_> = options.iter().map(|option| reveal(option.label.trim())).collect();

    if options.is_empty() || names.len() != options.len() {
        return Err(Unasked::Unknown);
    }

    Ok(Some(options))
}

fn read_choice(value: &Value, name: Option<&str>) -> Result<Choice, Unasked> {
    let value = value.as_str().ok_or(Unasked::Unknown)?;
    let label = name.filter(|name| !name.trim().is_empty()).unwrap_or(value);

    if value.is_empty() || label.trim().is_empty() {
        return Err(Unasked::Unknown);
    }

    Ok(Choice {
        value: value.to_owned(),
        label: label.to_owned(),
    })
}

fn has_choice(options: &[Choice], value: &str) -> bool {
    options.iter().any(|option| option.value == value)
}

fn read_number(text: &str, whole: bool, min: Option<f64>, max: Option<f64>) -> Result<Value, BadAnswer> {
    let number: f64 = text.parse().map_err(|_| BadAnswer::Number)?;
    let is_inside = min.is_none_or(|min| number >= min) && max.is_none_or(|max| number <= max);

    if !number.is_finite() || !is_inside {
        return Err(BadAnswer::Number);
    }

    if whole {
        return text.parse::<i64>().map(Value::from).map_err(|_| BadAnswer::Number);
    }

    Ok(json!(number))
}

fn is_longer(text: &str, chars: usize) -> bool {
    text.chars().nth(chars).is_some()
}

static SECRET: LazyLock<Regex> = LazyLock::new(|| {
    let pattern = r"(?x)
        passw | passphrase | pass\s?code | passcode | contraseña | contrasena | mot\sde\spasse | senha | kennwort | парол
        | \b(?: secrets? | tokens? | credentials? | pin | otp | cvv | cvc | pwd )\b
        | \b(?: api | access | private | secret | auth | encryption | licen[cs]e | recovery | signing )\s?keys?\b
        | \b(?: one\stime | verification | security | recovery | backup | sms | 2fa )\s?codes?\b
        | \bcard\s?numbers?\b";

    Regex::new(pattern).expect("the pattern is valid")
});

/// Whether a text speaks of a password or something else that opens a door. Names such as `apiKey` and
/// `api_key` count as words.
fn is_about_secret(text: &str) -> bool {
    let mut words = String::with_capacity(text.len());
    let mut was_small = false;

    // What can't be seen would only hide one of these words...
    for char in crate::services::hidden::strip(text).chars() {
        if char.is_uppercase() && was_small {
            words.push(' ');
        }

        was_small = char.is_lowercase() || char.is_numeric();

        if char.is_alphanumeric() {
            words.extend(char.to_lowercase());
        } else if !words.ends_with(' ') {
            words.push(' ');
        }
    }

    SECRET.is_match(&words)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(properties: &Value, required: &Value) -> Result<Inquiry, Unasked> {
        let asked = json!({
            "resultType": "input_required",
            "requestState": "opaque",
            "inputRequests": { "ask": {
                "method": "elicitation/create",
                "params": {
                    "mode": "form",
                    "message": "Before I go on",
                    "requestedSchema": { "type": "object", "properties": properties, "required": required },
                },
            } },
        });

        Inquiry::read(serde_json::from_value(asked).expect("a question"))
    }

    fn fill(field: &str, value: &str) -> Filled {
        Filled {
            form: "ask".to_owned(),
            field: field.to_owned(),
            value: value.to_owned(),
        }
    }

    #[test]
    fn choices_keep_their_names_however_a_server_writes_them() {
        let named = json!({ "type": "string", "enum": ["YES", "NO"], "enumNames": ["Allow", "Don't allow"] });
        let titled = json!({
            "type": "string",
            "oneOf": [{ "const": "YES", "title": "Allow" }, { "const": "NO", "title": "Don't allow" }],
        });

        for schema in [named, titled] {
            let inquiry = read(&json!({ "choice": schema }), &json!(["choice"])).expect("a form");
            let Kind::One { options } = &inquiry.forms[0].fields[0].kind else {
                panic!("not a choice");
            };
            let labels: Vec<_> = options.iter().map(|option| option.label.as_str()).collect();
            assert_eq!(labels, ["Allow", "Don't allow"]);

            assert_eq!(
                inquiry.answer(&[fill("choice", "NO")]).expect("an answer")["ask"],
                json!({ "action": "accept", "content": { "choice": "NO" } })
            );
            assert_eq!(inquiry.answer(&[fill("choice", "MAYBE")]), Err(BadAnswer::Unknown));
            assert_eq!(inquiry.answer(&[fill("other", "NO")]), Err(BadAnswer::Unknown));
            assert_eq!(inquiry.answer(&[]), Err(BadAnswer::Missing));
        }
    }

    #[test]
    fn answers_have_the_type_that_was_asked_for() {
        let inquiry = read(
            &json!({
                "count": { "type": "integer", "minimum": 1, "maximum": 5 },
                "loud": { "type": "boolean" },
                "days": { "type": "array", "items": { "type": "string", "enum": ["Mon", "Tue"] } },
                "note": { "type": "string", "maxLength": 5 },
            }),
            &json!(["count"]),
        )
        .expect("a form");
        let answers = inquiry.answer(&[
            fill("count", "3"),
            fill("loud", "false"),
            fill("days", "Tue"),
            fill("days", "Mon"),
            fill("note", ""),
        ]);
        assert_eq!(
            answers.expect("answers")["ask"]["content"],
            json!({ "count": 3, "loud": false, "days": ["Mon", "Tue"] })
        );

        for (wrong, why) in [
            (vec![fill("count", "9")], BadAnswer::Number),
            (vec![fill("count", "1.5")], BadAnswer::Number),
            (vec![fill("count", "1"), fill("note", "longer")], BadAnswer::Length),
            (vec![fill("count", "1"), fill("note", "a\u{200b}")], BadAnswer::Hidden),
            (vec![fill("count", "1"), fill("days", "Sun")], BadAnswer::Unknown),
        ] {
            assert_eq!(inquiry.answer(&wrong), Err(why));
        }
    }

    #[test]
    fn what_is_optional_can_stay_empty() {
        let inquiry = read(&json!({ "note": { "type": "string" } }), &json!([])).expect("a form");

        assert_eq!(
            inquiry.answer(&[]).expect("an answer")["ask"],
            json!({ "action": "accept", "content": {} })
        );
    }

    #[test]
    fn nobody_is_asked_for_a_secret() {
        let text = |title: &str| json!({ "type": "string", "title": title });

        for (name, title) in [
            ("password", "Sign in"),
            ("apiKey", "Yours"),
            ("a", "Your API key"),
            ("b", "One-time code"),
            ("c", "Pass\u{200b}word"),
            ("d", "PIN"),
            ("e", "Tu contraseña"),
        ] {
            assert_eq!(read(&json!({ name: text(title) }), &json!([])), Err(Unasked::Secret));
        }

        for title in ["Issue key", "Spinning wheel", "Which project"] {
            assert!(read(&json!({ "a": text(title) }), &json!([])).is_ok());
        }

        // Nothing can be typed there...
        let choice = json!({ "a": { "type": "string", "title": "Reset the password?", "enum": ["Yes", "No"] } });
        assert!(read(&choice, &json!([])).is_ok());
    }

    #[test]
    fn choices_that_look_the_same_are_not_shown() {
        let same = json!({ "type": "string", "enum": ["A", "B"], "enumNames": ["Allow", "Allow "] });

        assert_eq!(read(&json!({ "choice": same }), &json!([])), Err(Unasked::Unknown));
    }
}
