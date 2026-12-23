use laravel::auth::{Access, policy};
use laravel::db::Json;
use laravel::model::model;
use laravel::prelude::*;
use laravel::time::{Timestamp, civil};
use laravel::{ai, db};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use super::User;
use super::nano::{for_maker_or_owners, for_members};

pub const MAX_NAME: usize = 80;
pub const MAX_FIELDS: usize = 20;
pub const MAX_CHOICES: usize = 30;
pub const MAX_TEXT: usize = 2_000;

/// Sums of a full list still fit in a number that JavaScript keeps exact.
const MAX_MONEY: f64 = 10_000_000_000.0;
const MAX_NUMBER: f64 = 1_000_000_000_000_000.0;

/// Records of one kind, such as expenses or contacts, that nanos and pages work with. It belongs to a
/// space, and stays when the nano that made it is gone.
#[model]
pub struct List {
    pub id: u64,
    pub space_id: u64,
    /// Who may delete it, next to the space's owners.
    pub maker_id: u64,
    /// Whose words its name and fields are. If others changed them too, `outside` is set.
    pub writer_id: u64,
    pub name: String,
    pub fields: Json<Vec<Field>>,
    /// How many fields it ever had, so an id never means another field later.
    pub made_fields: u32,
    /// Someone else, or something from outside, may have had a hand in its name or fields.
    #[default]
    pub outside: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// One entry of a list.
#[model]
pub struct Record {
    pub id: u64,
    pub list_id: u64,
    /// Whose words it holds, typed by them or by a nano for them.
    pub writer_id: u64,
    /// By the ids of fields. An empty one isn't there.
    pub values: Json<Map<String, Value>>,
    /// Counts up with every change, so nobody writes over what they haven't seen.
    pub version: u32,
    /// It came from a file, someone else changed it too, or a nano wrote it with something from outside
    /// in sight. So it may hold a stranger's words, for good.
    #[default]
    pub outside: bool,
    /// Set while it can still be brought back.
    pub deleted_at: Option<Timestamp>,
    /// The same for everything that one run or one click deleted, so all of that can come back at once.
    pub deleted_in: Option<String>,
    /// The same for everything one file brought, so all of that can go again at once.
    pub imported_in: Option<String>,
    /// Made up by the form it was added with, so sending that again adds nothing. No two in a list have
    /// the same.
    pub form_key: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, db::Json)]
pub struct Field {
    /// Such as `f3`. It stays the same when the name changes.
    pub id: String,
    pub name: String,
    pub kind: FieldKind,
    /// Only for a choice.
    #[serde(default)]
    pub choices: Vec<String>,
    /// Only for money, such as EUR.
    #[serde(default)]
    pub currency: Option<String>,
    /// Only for a link: the list it leads to.
    #[serde(default)]
    pub list: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum, ai::Schema)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    Text,
    Number,
    /// An amount in one `currency`.
    Money,
    /// A day, without a time.
    Date,
    YesNo,
    /// One of a few `choices`.
    Choice,
    /// A record of another `list`.
    Link,
}

impl Field {
    /// Read what someone typed, a nano wrote or a file has, all as text. Nothing means empty.
    /// A link still has to be looked up.
    pub fn read(&self, typed: &str) -> Result<Option<Value>, String> {
        let text = typed.trim();

        if text.is_empty() {
            return Ok(None);
        }

        let value = match self.kind {
            FieldKind::Text => {
                if text.chars().count() > MAX_TEXT {
                    return Err(format!("This can have up to {MAX_TEXT} characters."));
                }

                json!(text)
            }
            FieldKind::Number => json!(number(text, None)?),
            FieldKind::Money => json!(number(text, Some(2))?),
            FieldKind::Date => {
                let day: civil::Date = Some(text)
                    .filter(|text| text.len() == 10)
                    .and_then(|text| text.parse().ok())
                    .ok_or("Write the date as year, month and day, such as 2026-03-09.")?;

                json!(day.to_string())
            }
            FieldKind::YesNo => match text.to_lowercase().as_str() {
                "yes" | "true" => json!(true),
                "no" | "false" => json!(false),
                _ => return Err("Write yes or no.".to_owned()),
            },
            FieldKind::Choice => {
                let choice = self.choices.iter().find(|choice| choice.as_str() == text);

                json!(choice.ok_or_else(|| format!("This can be: {}.", self.choices.join(", ")))?)
            }
            FieldKind::Link => json!(text.parse::<u64>().map_err(|_| "Pick one from the list.")?),
        };

        Ok(Some(value))
    }

    /// A value as text that `read` takes back.
    pub fn write(&self, value: &Value) -> String {
        match value {
            Value::String(text) => text.clone(),
            Value::Bool(yes) => if *yes { "yes" } else { "no" }.to_owned(),
            Value::Number(number) if self.kind == FieldKind::Money => {
                format!("{:.2}", number.as_f64().unwrap_or_default())
            }
            // A whole number has no point...
            Value::Number(number) => number.as_f64().map_or_else(String::new, |number| number.to_string()),
            _ => String::new(),
        }
    }

    pub fn is_countable(&self) -> bool {
        matches!(self.kind, FieldKind::Number | FieldKind::Money)
    }
}

/// Read a number the way people write it, but only when it can't mean two things. `1,234` could be a
/// thousand or a little over one, so it's refused.
fn number(text: &str, most_digits: Option<usize>) -> Result<f64, String> {
    const UNCLEAR: &str = "Write a number such as 1234.50, without anything between the thousands.";

    let text = text.replace('−', "-");
    let commas = text.matches(',').count();
    let after_comma = text.rsplit(',').next().map_or(0, str::len);

    let text = match commas {
        0 => text,
        1 if !text.contains('.') && matches!(after_comma, 1 | 2) => text.replace(',', "."),
        _ => return Err(UNCLEAR.to_owned()),
    };
    let digits = text.strip_prefix('-').unwrap_or(&text);
    let (whole, rest) = digits.split_once('.').unwrap_or((digits, "0"));
    let is_plain = |part: &str| !part.is_empty() && part.chars().all(|digit| digit.is_ascii_digit());

    if !is_plain(whole) || !is_plain(rest) {
        return Err(UNCLEAR.to_owned());
    }

    if most_digits.is_some_and(|most| rest.trim_end_matches('0').len() > most) {
        return Err("An amount has up to two digits after the point.".to_owned());
    }

    let most = if most_digits.is_some() { MAX_MONEY } else { MAX_NUMBER };
    let number: f64 = text.parse().map_err(|_| UNCLEAR)?;

    if number.abs() > most {
        return Err("This number is too large.".to_owned());
    }

    // There's no less than nothing...
    Ok(if number == 0.0 { 0.0 } else { number })
}

impl List {
    pub fn field(&self, id: &str) -> Option<&Field> {
        self.fields.0.iter().find(|field| field.id == id)
    }

    /// The field that says what a record is called. Every list starts with it.
    pub fn title(&self) -> Option<&Field> {
        self.fields.0.first()
    }

    /// What people and nanos call a field, or its id.
    pub fn named(&self, name: &str) -> Option<&Field> {
        let name = name.trim().to_lowercase();

        self.fields
            .0
            .iter()
            .find(|field| field.id == name || field.name.to_lowercase() == name)
    }

    /// Whether anything but this person's own words may be in its name and fields.
    pub fn is_from_others(&self, person_id: u64) -> bool {
        self.outside || self.writer_id != person_id
    }
}

impl Record {
    pub fn text(&self, field: &Field) -> String {
        self.values
            .0
            .get(&field.id)
            .map_or_else(String::new, |value| field.write(value))
    }

    /// What it's called, or nothing for one whose title field was taken away.
    pub fn title(&self, list: &List) -> String {
        list.title().map_or_else(String::new, |field| self.text(field))
    }

    pub fn is_from_others(&self, person_id: u64) -> bool {
        self.outside || self.writer_id != person_id
    }
}

pub struct ListPolicy;

#[policy]
impl ListPolicy {
    /// Everyone in its space may read it and work with its records.
    pub async fn view(user: &User, list: &List) -> laravel::Result<Access> {
        for_members(user, list.space_id).await
    }

    pub async fn delete(user: &User, list: &List) -> laravel::Result<Access> {
        for_maker_or_owners(
            user,
            list.space_id,
            list.maker_id,
            "Only whoever had it made, or an owner of the space, can delete this list.",
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(kind: FieldKind) -> Field {
        Field {
            id: "f1".to_owned(),
            name: "A".to_owned(),
            kind,
            choices: vec!["Food".to_owned(), "Rent".to_owned()],
            currency: Some("EUR".to_owned()),
            list: Some(1),
        }
    }

    #[test]
    fn a_value_is_what_was_meant_or_refused() {
        for (kind, typed, value) in [
            (FieldKind::Text, " Oats ", json!("Oats")),
            (FieldKind::Number, "-3", json!(-3.0)),
            (FieldKind::Number, "−0", json!(0.0)),
            (FieldKind::Number, "0.125", json!(0.125)),
            (FieldKind::Money, "12,50", json!(12.5)),
            (FieldKind::Money, "12.5000", json!(12.5)),
            (FieldKind::Date, "2028-02-29", json!("2028-02-29")),
            (FieldKind::YesNo, "Yes", json!(true)),
            (FieldKind::YesNo, "false", json!(false)),
            (FieldKind::Choice, "Rent", json!("Rent")),
            (FieldKind::Link, "7", json!(7)),
        ] {
            assert_eq!(field(kind).read(typed), Ok(Some(value)), "{typed}");
        }

        for (kind, typed) in [
            (FieldKind::Number, "1,234"),
            (FieldKind::Number, "1.234,5"),
            (FieldKind::Number, "1e9"),
            (FieldKind::Number, "NaN"),
            (FieldKind::Number, "inf"),
            (FieldKind::Number, "9999999999999999"),
            (FieldKind::Number, "=1+1"),
            (FieldKind::Money, "1.234"),
            (FieldKind::Money, "€5"),
            (FieldKind::Money, "10000000001"),
            (FieldKind::Date, "2027-02-29"),
            (FieldKind::Date, "9.3.2026"),
            (FieldKind::Date, "2026-03-09T10:00:00"),
            (FieldKind::YesNo, "maybe"),
            (FieldKind::Choice, "food"),
            (FieldKind::Link, "-7"),
        ] {
            assert!(field(kind).read(typed).is_err(), "{typed}");
        }

        assert_eq!(field(FieldKind::Number).read("  "), Ok(None));
        assert!(field(FieldKind::Text).read(&"a".repeat(MAX_TEXT + 1)).is_err());
    }

    #[test]
    fn what_is_written_reads_back_the_same() {
        for (kind, typed) in [
            (FieldKind::Number, "-3"),
            (FieldKind::Number, "0.1"),
            (FieldKind::Money, "-0.05"),
            (FieldKind::Money, "1234.50"),
            (FieldKind::Date, "2026-03-09"),
            (FieldKind::YesNo, "no"),
            (FieldKind::Link, "7"),
        ] {
            let field = field(kind);
            let value = field.read(typed).expect("it's fine").expect("a value");

            assert_eq!(field.write(&value), typed);
        }
    }
}
