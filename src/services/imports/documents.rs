//! Gets the JSON out of whatever someone sent: files, a .zip of them, or a bot's reply with text around it.

use std::time::Instant;

use serde::Deserialize;
use serde::de::{Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::Value;

use super::{File, Skipped, TOO_SLOW, grok_bot};
use crate::services::zip::{Zip, is_zip};

/// How much text one import can have, so reading it never takes long.
pub const MAX_BYTES: usize = 4_000_000;

/// How many texts, numbers, lists and so on one import can have. Each takes far more memory than it has text.
pub const MAX_VALUES: usize = 200_000;

/// How many places in a text are tried that turn out to hold something else.
const MAX_TRIES: usize = 50;

/// What is said about a file there's nothing in.
pub const NOTHING: &str = "There are no bots in it.";
const CUT_OFF: &str = "It’s broken or cut off, so not all of it was read. Ask the bot for it again.";
const CLUTTERED: &str = "There’s too much else in it, so not all of it was read. Send only what the bot wrote.";
const NEWER: &str = "It was made for a newer version of Nanocrew.";
const NOT_TEXT: &str = "It isn’t text.";
const OTHER_KIND: &str = "Nanocrew only reads .json, .md and .txt files.";
const INNER_ZIP: &str = "It’s a .zip in the .zip. Choose it by itself.";
const OWN_FOLDER: &str = "It’s in a bot’s own folder, and those files stay where they are.";
/// What says nothing about why there are no bots.
pub const NOT_FOR_US: [&str; 3] = [NOTHING, OTHER_KIND, OWN_FOLDER];
pub const NO_ROOM: &str = "There’s too much in this import. Import it in parts.";

/// Every export found, and the files that hold none.
#[derive(Default)]
pub struct Documents {
    pub exports: Vec<Value>,
    pub skipped: Vec<Skipped>,
    values: usize,
}

/// How many values some JSON has, found out without keeping any.
pub struct Count(pub usize);

impl<'de> Deserialize<'de> for Count {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(Counter)
    }
}

struct Counter;

impl<'de> Visitor<'de> for Counter {
    type Value = Count;

    fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        formatter.write_str("JSON")
    }

    fn visit_unit<E>(self) -> Result<Count, E> {
        Ok(Count(1))
    }

    fn visit_bool<E>(self, _: bool) -> Result<Count, E> {
        Ok(Count(1))
    }

    fn visit_i64<E>(self, _: i64) -> Result<Count, E> {
        Ok(Count(1))
    }

    fn visit_u64<E>(self, _: u64) -> Result<Count, E> {
        Ok(Count(1))
    }

    fn visit_f64<E>(self, _: f64) -> Result<Count, E> {
        Ok(Count(1))
    }

    fn visit_str<E>(self, _: &str) -> Result<Count, E> {
        Ok(Count(1))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut list: A) -> Result<Count, A::Error> {
        let mut count = 1;

        while let Some(Count(more)) = list.next_element()? {
            count += more;
        }

        Ok(Count(count))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut fields: A) -> Result<Count, A::Error> {
        let mut count = 1;

        while let Some((_, Count(more))) = fields.next_entry::<IgnoredAny, Count>()? {
            count += more;
        }

        Ok(Count(count))
    }
}

pub fn read(files: &[File], until: Instant) -> Result<Documents, &'static str> {
    let mut documents = Documents::default();
    let mut room = MAX_BYTES;

    for file in files {
        if !is_zip(&file.bytes) {
            room = room.checked_sub(file.bytes.len()).ok_or(NO_ROOM)?;
            documents.add(&file.name, &file.bytes)?;

            continue;
        }

        let zip = Zip::open(&file.bytes)?;

        for entry in zip.entries() {
            match why_not(&entry.path) {
                None => {}
                Some("") => continue,
                Some(reason) => {
                    documents.skip(&entry.path, reason);

                    continue;
                }
            }

            if Instant::now() > until {
                return Err(TOO_SLOW);
            }

            match zip.read(entry, &mut room) {
                Ok(bytes) => documents.add(&entry.path, &bytes)?,
                Err(_) if room == 0 => return Err(NO_ROOM),
                Err(reason) => documents.skip(&entry.path, reason),
            }
        }
    }

    Ok(documents)
}

impl Documents {
    fn add(&mut self, name: &str, bytes: &[u8]) -> Result<(), &'static str> {
        let Some(text) = decode(bytes) else {
            self.skip(name, NOT_TEXT);

            return Ok(());
        };

        let (exports, problem) = find(&text, &mut self.values);

        if self.values > MAX_VALUES {
            return Err(NO_ROOM);
        }

        if let Some(reason) = problem.or(exports.is_empty().then_some(NOTHING)) {
            self.skip(name, reason);
        }

        self.exports.extend(exports);

        Ok(())
    }

    fn skip(&mut self, name: &str, reason: &'static str) {
        self.skipped.push(Skipped {
            name: name.to_owned(),
            reason,
        });
    }
}

/// Why a file in a .zip isn't read, if it isn't. Nothing is said about those that computers put there.
fn why_not(path: &str) -> Option<&'static str> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let ending = name.rsplit_once('.').map(|(_, ending)| ending.to_lowercase());
    let is_in = |test: fn(&str) -> bool| path.split('/').any(test);

    if is_in(|part| part == "__MACOSX" || part.starts_with('.') && part != ".") {
        return Some("");
    }

    // A bot's own files can look like an export...
    if is_in(|part| part.eq_ignore_ascii_case("workspace")) {
        return Some(OWN_FOLDER);
    }

    match ending.as_deref() {
        Some("json" | "md" | "txt") => None,
        Some("zip") => Some(INNER_ZIP),
        _ => Some(OTHER_KIND),
    }
}

pub fn decode(bytes: &[u8]) -> Option<String> {
    let (encoding, mark) = encoding_rs::Encoding::for_bom(bytes).unwrap_or((encoding_rs::UTF_8, 0));
    let text = encoding.decode_without_bom_handling_and_without_replacement(&bytes[mark..])?;

    (!text.contains('\0')).then(|| text.into_owned())
}

/// The exports in a text, whatever is around them, and what's wrong with the rest of it. After a broken one
/// nothing else is read, because its parts could be mistaken for bots.
fn find(text: &str, values: &mut usize) -> (Vec<Value>, Option<&'static str>) {
    let before = *values;
    let found = scan(text, values);

    // Chats like to make quotes look nice...
    if found.1 == Some(CUT_OFF) && text.contains(['“', '”']) {
        let mut again = before;
        let repaired = scan(&text.replace(['“', '”'], "\""), &mut again);
        *values = again.max(*values);

        if repaired.1.is_none() || repaired.0.len() > found.0.len() {
            return repaired;
        }
    }

    found
}

fn scan(text: &str, counted: &mut usize) -> (Vec<Value>, Option<&'static str>) {
    let mut found = Vec::new();
    let mut tries = 0;
    let mut at = 0;

    while let Some(start) = text[at..].find(['{', '[']).map(|next| at + next) {
        at = start + 1;

        if !may_start(&text[start..]) {
            continue;
        }

        if tries == MAX_TRIES {
            return (found, Some(CLUTTERED));
        }

        let mut values = serde_json::Deserializer::from_str(&text[start..]).into_iter::<Count>();

        match values.next() {
            Some(Ok(Count(count))) => {
                let end = start + values.byte_offset();
                *counted += count;

                if *counted > MAX_VALUES {
                    return (found, Some(NO_ROOM));
                }

                let Ok(value) = serde_json::from_str(&text[start..end]) else {
                    return (found, Some(CUT_OFF));
                };
                at = end;

                match exports_in(value) {
                    Ok(exports) => found.extend(exports),
                    Err(reason) => return (found, Some(reason)),
                }
            }
            _ if grok_bot::looks_like_one(&text[start..]) => return (found, Some(CUT_OFF)),
            _ => tries += 1,
        }
    }

    (found, None)
}

/// Whether what starts here can be an object or a list of them, and not just a bracket in a sentence.
fn may_start(text: &str) -> bool {
    let inside = text[1..].trim_start();

    if text.starts_with('{') {
        inside.starts_with(['"', '“', '”'])
    } else {
        inside.starts_with('{')
    }
}

fn exports_in(value: Value) -> Result<Vec<Value>, &'static str> {
    match value {
        Value::Array(values) => {
            let mut found = Vec::new();

            for value in values.into_iter().filter(Value::is_object) {
                found.extend(exports_in(value)?);
            }

            Ok(found)
        }
        value if grok_bot::is_newer(&value) => Err(NEWER),
        value if grok_bot::is_export(&value) => Ok(vec![value]),
        value if grok_bot::is_bot(&value) => Ok(vec![serde_json::json!({ "bots": [value] })]),
        _ => Ok(Vec::new()),
    }
}
