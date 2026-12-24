//! Gets the JSON out of whatever someone sent: files, a .zip of them, or a bot's reply with text around it.

use serde_json::Value;

use super::{File, Skipped, grok_bot};
use crate::services::zip::{Zip, is_zip};

/// How much text one import can have, so reading it never takes long.
pub const MAX_BYTES: usize = 4_000_000;

/// How many places in a text are tried that turn out to hold something else.
const MAX_TRIES: usize = 50;

/// What is said about a file there's nothing in.
pub const NOTHING: &str = "There are no bots in it.";
const CUT_OFF: &str = "It’s broken or cut off, so nothing of it was read. Ask the bot for this file again.";
const NEWER: &str = "It was made for a newer version of Nanocrew.";
const NOT_TEXT: &str = "It isn’t text.";
const NO_ROOM: &str = "There’s too much in this import. Import it in parts.";

/// Every export found, and the files that hold none.
#[derive(Default)]
pub struct Documents {
    pub exports: Vec<Value>,
    pub skipped: Vec<Skipped>,
}

pub fn read(files: &[File]) -> Result<Documents, &'static str> {
    let mut documents = Documents::default();
    let mut room = MAX_BYTES;

    for file in files {
        if !is_zip(&file.bytes) {
            room = room.checked_sub(file.bytes.len()).ok_or(NO_ROOM)?;
            documents.add(&file.name, &file.bytes);

            continue;
        }

        let zip = Zip::open(&file.bytes)?;

        for entry in zip.entries().iter().filter(|entry| is_ours(&entry.path)) {
            match zip.read(entry, room) {
                Ok(bytes) => {
                    room -= bytes.len();
                    documents.add(&entry.path, &bytes);
                }
                Err(_) if entry.size > room => return Err(NO_ROOM),
                Err(reason) => documents.skip(&entry.path, reason),
            }
        }
    }

    Ok(documents)
}

impl Documents {
    fn add(&mut self, name: &str, bytes: &[u8]) {
        let Some(text) = decode(bytes) else {
            return self.skip(name, NOT_TEXT);
        };

        match find(&text) {
            Ok(exports) if exports.is_empty() => self.skip(name, NOTHING),
            Ok(exports) => self.exports.extend(exports),
            Err(reason) => self.skip(name, reason),
        }
    }

    fn skip(&mut self, name: &str, reason: &'static str) {
        self.skipped.push(Skipped {
            name: name.to_owned(),
            reason,
        });
    }
}

/// Files that may hold an export. Bots like to put other things in there too, which aren't for us.
fn is_ours(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    let ending = name.rsplit_once('.').map(|(_, ending)| ending.to_lowercase());
    // A bot's own files can look like an export...
    let is_elsewhere = path.split('/').any(|part| {
        part == "__MACOSX" || part.eq_ignore_ascii_case("workspace") || part.starts_with('.') && part != "."
    });

    !is_elsewhere && ending.is_some_and(|ending| ["json", "md", "txt"].contains(&ending.as_str()))
}

fn decode(bytes: &[u8]) -> Option<String> {
    let (encoding, mark) = encoding_rs::Encoding::for_bom(bytes).unwrap_or((encoding_rs::UTF_8, 0));
    let text = encoding.decode_without_bom_handling_and_without_replacement(&bytes[mark..])?;

    (!text.contains('\0')).then(|| text.into_owned())
}

/// The exports in a text, whatever is around them. A broken one says so, because the rest of it could be
/// mistaken for all there is.
fn find(text: &str) -> Result<Vec<Value>, &'static str> {
    match scan(text) {
        // Chats like to make quotes look nice...
        Err(CUT_OFF) if text.contains(['“', '”']) => scan(&text.replace(['“', '”'], "\"")),
        found => found,
    }
}

fn scan(text: &str) -> Result<Vec<Value>, &'static str> {
    let mut found = Vec::new();
    let mut tries = 0;
    let mut at = 0;

    while tries < MAX_TRIES
        && let Some(start) = text[at..].find(['{', '[']).map(|next| at + next)
    {
        at = start + 1;

        if !may_start(&text[start..]) {
            continue;
        }

        let mut values = serde_json::Deserializer::from_str(&text[start..]).into_iter::<Value>();

        match values.next() {
            Some(Ok(value)) => {
                at = start + values.byte_offset();
                found.extend(exports_in(value)?);
            }
            _ if grok_bot::looks_like_one(&text[start..]) => return Err(CUT_OFF),
            _ => tries += 1,
        }
    }

    Ok(found)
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
