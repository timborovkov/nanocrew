//! A file of JSON or YAML that a stranger wrote, and how much work may go into it.

use std::cell::Cell;
use std::fmt;

use serde::de::{DeserializeSeed, Deserializer, Error, MapAccess, SeqAccess, Visitor};
use serde_json::{Map, Number, Value};

use super::steps::took;

/// Room for every name and every value. In memory a small one takes a hundred times its size, so how
/// big the file is says little. This many take 100 to 200 MB, and Stripe's description has half of them.
const MAX_NODES: usize = 600_000;
/// How many bytes may be looked at for everything that's read out of it, so nothing that's small but
/// leads to a lot can go on for long. The biggest that people use take 200,000.
const MAX_EFFORT: usize = 10_000_000;
/// What finding something in it takes, besides reading where it is.
const LOOKUP: usize = 50;
const MAX_REFERENCES: usize = 8;
const MAX_REFERENCE_BYTES: usize = 1000;

#[derive(Debug, PartialEq, Eq)]
pub enum Unreadable {
    NotOne,
    TooMuch,
}

pub struct Document {
    pub root: Value,
    effort: Cell<usize>,
}

impl Document {
    pub fn new(root: Value) -> Self {
        Self {
            root,
            effort: Cell::new(MAX_EFFORT),
        }
    }

    /// Read a file, and stop as soon as there's too much in it.
    pub fn read(text: &str) -> Result<Self, Unreadable> {
        let left = Cell::new(MAX_NODES);
        let nodes = Counted(&left);
        let mut is_too_much = false;
        let root = if text.trim_start().starts_with('{') {
            let mut json = serde_json::Deserializer::from_str(text);
            let root = nodes.deserialize(&mut json);

            root.and_then(|root| json.end().map(|()| root)).ok()
        } else {
            // It has limits of its own, such as for names that stand for something else...
            let limits = serde_saphyr::options! {
                with_snippet: false,
                budget: serde_saphyr::budget! { max_nodes: MAX_NODES },
            };
            let root =
                serde_saphyr::with_deserializer_from_str_with_options(text, limits, |yaml| nodes.deserialize(yaml));
            is_too_much = matches!(root, Err(serde_saphyr::Error::Budget { .. }));

            root.ok()
        };

        match root {
            Some(root) if root.is_object() => Ok(Self::new(root)),
            None if is_too_much || left.get() == 0 => Err(Unreadable::TooMuch),
            _ => Err(Unreadable::NotOne),
        }
    }

    /// Say that this many bytes are looked at. False once that was too much for one document.
    pub fn looks_at(&self, bytes: usize) -> bool {
        let left = self.effort.get().checked_sub(bytes);
        self.effort.set(left.unwrap_or_default());

        left.is_some()
    }

    /// Whether some of what was read from it may be missing, because it was too much.
    pub fn is_spent(&self) -> bool {
        self.effort.get() == 0
    }

    /// What a reference leads to in the same document. `None` for one in another, and for a loop.
    pub fn resolve<'a>(&'a self, value: &'a Value) -> Option<&'a Value> {
        match value.get("$ref") {
            Some(reference) => self.follow(reference.as_str()?),
            None => Some(value),
        }
    }

    pub fn follow(&self, reference: &str) -> Option<&Value> {
        let mut found = self.find(reference)?;

        for _ in 0..MAX_REFERENCES {
            // A schema may be nothing but another name for the next...
            match found.get("$ref") {
                Some(next) => found = self.find(next.as_str()?)?,
                None => return Some(found),
            }
        }

        None
    }

    fn find(&self, reference: &str) -> Option<&Value> {
        if reference.len() > MAX_REFERENCE_BYTES || !self.looks_at(reference.len() + LOOKUP) {
            return None;
        }

        took(reference.len() + LOOKUP);

        self.root.pointer(&crate::services::mcp::json_schema::decode(
            reference.strip_prefix('#')?,
        )?)
    }
}

/// One value, and how many more there may be.
#[derive(Clone, Copy)]
struct Counted<'a>(&'a Cell<usize>);

impl Counted<'_> {
    fn count<E: Error>(self) -> Result<(), E> {
        let left = self.0.get().checked_sub(1).ok_or_else(|| E::custom("too much in it"))?;
        self.0.set(left);

        Ok(())
    }
}

impl<'de> DeserializeSeed<'de> for Counted<'_> {
    type Value = Value;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        self.count()?;
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for Counted<'_> {
    type Value = Value;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("JSON or YAML")
    }

    fn visit_bool<E>(self, value: bool) -> Result<Value, E> {
        Ok(Value::Bool(value))
    }

    fn visit_i64<E>(self, value: i64) -> Result<Value, E> {
        Ok(Value::Number(value.into()))
    }

    fn visit_u64<E>(self, value: u64) -> Result<Value, E> {
        Ok(Value::Number(value.into()))
    }

    fn visit_f64<E>(self, value: f64) -> Result<Value, E> {
        Ok(Number::from_f64(value).map_or(Value::Null, Value::Number))
    }

    fn visit_str<E>(self, value: &str) -> Result<Value, E> {
        Ok(Value::String(value.to_owned()))
    }

    fn visit_string<E>(self, value: String) -> Result<Value, E> {
        Ok(Value::String(value))
    }

    fn visit_unit<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_none<E>(self) -> Result<Value, E> {
        Ok(Value::Null)
    }

    fn visit_some<D: Deserializer<'de>>(self, deserializer: D) -> Result<Value, D::Error> {
        deserializer.deserialize_any(self)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut parts: A) -> Result<Value, A::Error> {
        let mut values = Vec::new();

        while let Some(value) = parts.next_element_seed(self)? {
            values.push(value);
        }

        values.shrink_to_fit();

        Ok(Value::Array(values))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut parts: A) -> Result<Value, A::Error> {
        let mut fields = Map::new();

        while let Some(name) = parts.next_key::<String>()? {
            self.count()?;
            fields.insert(name, parts.next_value_seed(self)?);
        }

        Ok(Value::Object(fields))
    }
}
