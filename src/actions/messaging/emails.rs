use serde_json::{Map, Value};

/// An email that a connected tool sends or saves, so a card can show it as one. `resources/js/lib/emails.ts`
/// goes by the same rules, and `tests/fixtures/emails.json` holds both to the same answers.
#[derive(Debug, PartialEq, Eq)]
pub struct Email {
    pub does: Does,
    /// Who it's for and what it's about. Each value is one line.
    pub lines: Vec<(&'static str, String)>,
    pub text: String,
    /// Every other input. Whoever answers has to see those too.
    pub rest: Map<String, Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Does {
    Send,
    Draft,
}

/// What servers call them, without capitals and underscores. The first that fits counts.
const TO: &[&str] = &[
    "to",
    "torecipients",
    "recipients",
    "recipient",
    "toemails",
    "toemail",
    "toaddresses",
    "toaddress",
];
const CC: &[&str] = &["cc", "ccrecipients"];
const BCC: &[&str] = &["bcc", "bccrecipients"];
const SUBJECT: &[&str] = &["subject"];
const TEXT: &[&str] = &[
    "body",
    "textbody",
    "bodytext",
    "plaintext",
    "text",
    "message",
    "content",
    "htmlbody",
    "bodyhtml",
    "html",
];

/// What makes a draft, together with that word.
const SAVES: &[&str] = &["create", "save", "write", "make", "update", "compose", "new"];

/// What says that a tool is for email, whoever it writes to.
const MAIL: &[&str] = &["mail", "email", "emails", "mails", "gmail"];

impl Email {
    /// None if it isn't plainly one. Then the card shows the call as it is.
    pub fn of(tool: &str, arguments: &Value) -> Option<Self> {
        let (_, name) = tool.split_once("__")?;
        let name = words(name);
        let mut rest = arguments.as_object()?.clone();
        let does = Does::of(&name, &rest)?;
        let to = take(&mut rest, TO, addresses)?;

        // A payment can go to someone about something, too...
        if !name.iter().any(|word| MAIL.contains(&word.as_str())) && !to.split(',').all(is_address) {
            return None;
        }

        let mut lines = vec![("To", to)];
        let copies = [("Cc", CC), ("Bcc", BCC)];

        for (label, names) in copies {
            lines.extend(take(&mut rest, names, addresses).map(|value| (label, value)));
        }

        rest.retain(|name, value| !(is_empty(value) && copies.iter().any(|(_, names)| is_one_of(name, names))));
        lines.push(("Subject", take(&mut rest, SUBJECT, line)?));
        let text = take(&mut rest, TEXT, |value| value.as_str().map(str::to_owned))?;

        Some(Self {
            does,
            lines,
            text,
            rest,
        })
    }
}

impl Does {
    /// Going by the words in the tool's name, because its owner says yes to exactly this. None if an input
    /// says something else, such as `send` for a draft.
    fn of(name: &[String], inputs: &Map<String, Value>) -> Option<Self> {
        let has = |word: &str| name.iter().any(|known| known == word);
        let is_on = |word: &str| {
            inputs
                .iter()
                .any(|(name, value)| !is_off(value) && words(name).iter().any(|known| known == word))
        };

        match (has("send"), has("draft")) {
            (true, false) if !is_on("draft") => Some(Self::Send),
            (false, true)
                if !is_on("send")
                    && (name.first().is_some_and(|word| word == "draft") || SAVES.iter().any(|word| has(word))) =>
            {
                Some(Self::Draft)
            }
            _ => None,
        }
    }
}

/// The words of a name such as `create_draft` or `sendMail`.
fn words(name: &str) -> Vec<String> {
    let mut words = vec![String::new()];
    let mut was_small = false;

    for letter in name.chars() {
        if !letter.is_ascii_alphanumeric() || (was_small && letter.is_ascii_uppercase()) {
            words.push(String::new());
        }

        if let Some(word) = words.last_mut().filter(|_| letter.is_ascii_alphanumeric()) {
            word.push(letter.to_ascii_lowercase());
        }

        was_small = letter.is_ascii_lowercase() || letter.is_ascii_digit();
    }

    words.retain(|word| !word.is_empty());

    words
}

fn is_one_of(name: &str, names: &[&str]) -> bool {
    let name: String = name
        .chars()
        .filter(|letter| !matches!(letter, '_' | '-'))
        .collect::<String>()
        .to_ascii_lowercase();

    names.contains(&name.as_str())
}

/// Take the first of these inputs that can be read as what it should be.
fn take<T>(inputs: &mut Map<String, Value>, names: &[&str], read: impl Fn(&Value) -> Option<T>) -> Option<T> {
    let (name, value) = names.iter().find_map(|wanted| {
        inputs
            .iter()
            .filter(|(name, _)| is_one_of(name, &[wanted]))
            .find_map(|(name, value)| Some((name.clone(), read(value)?)))
    })?;
    inputs.remove(&name);

    Some(value)
}

fn addresses(value: &Value) -> Option<String> {
    let all: Vec<_> = match value {
        Value::Array(all) => all.iter().map(line).collect::<Option<_>>()?,
        one => vec![line(one)?],
    };

    (!all.is_empty() && all.iter().all(|address| address.contains('@'))).then(|| all.join(", "))
}

/// Whether it's `name@domain`, or that in angle brackets after a name.
fn is_address(text: &str) -> bool {
    let text = text.trim();
    let address = text
        .strip_suffix('>')
        .and_then(|text| text.rsplit_once('<'))
        .map_or(text, |(_, address)| address);
    let is_plain = |part: &str| {
        !part.is_empty()
            && !part
                .chars()
                .any(|letter| letter.is_whitespace() || matches!(letter, '@' | '<' | '>'))
    };

    address.split_once('@').is_some_and(|(name, domain)| {
        let has_dot = domain
            .split_once('.')
            .is_some_and(|(start, end)| !start.is_empty() && !end.is_empty());

        is_plain(name) && is_plain(domain) && has_dot
    })
}

fn is_off(value: &Value) -> bool {
    is_empty(value) || *value == Value::Bool(false) || value.as_i64() == Some(0) || value == "false"
}

fn line(value: &Value) -> Option<String> {
    let text = value.as_str()?;

    (!text.contains('\n')).then(|| text.to_owned())
}

fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.is_empty(),
        Value::Array(all) => all.is_empty(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn an_email_is_told_from_other_calls() {
        let cases: Vec<Value> =
            serde_json::from_str(include_str!("../../../tests/fixtures/emails.json")).expect("cases");
        assert!(cases.len() > 5);

        for case in cases {
            let email = Email::of(case["tool"].as_str().expect("a name"), &case["arguments"]).map(|email| {
                json!({
                    "does": match email.does {
                        Does::Send => "send",
                        Does::Draft => "draft",
                    },
                    "lines": email.lines,
                    "text": email.text,
                    "rest": email.rest,
                })
            });

            assert_eq!(email.unwrap_or_default(), case["email"], "{}", case["it"]);
        }
    }
}
