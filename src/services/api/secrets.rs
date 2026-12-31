//! Keeps a key out of what an API answers. Some repeat what they were sent, and a nano never gets to
//! see a key.

use std::borrow::Cow;
use std::collections::BTreeSet;

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE_NO_PAD};
use regex::bytes::Regex;
use serde_json::json;

use super::request::encode;
use super::steps::took;
use crate::services::mcp::Credential;

/// Something to take out of an answer has to be long enough not to take out ordinary words.
const MIN_SECRET_CHARS: usize = 6;
const HIDDEN: &str = "[your owner's key]";
/// How often JSON can be inside a text in JSON for a key in it to be found.
const MAX_LEVELS: usize = 3;

/// An answer without the key that was sent along, in any of the ways it's usually written.
pub fn without_secret(text: String, credential: &Credential) -> String {
    let secret = match credential {
        Credential::None => return text,
        Credential::Bearer(secret) | Credential::Header(_, secret) => secret,
    };
    // Most ways to write a plain one are the same...
    let written: BTreeSet<String> = parts(secret).iter().flat_map(|part| ways_to_write(part)).collect();
    let mut plain = Plain {
        text: text.clone(),
        starts: Vec::new(),
    };
    // An answer can be nothing but keys, so each byte is only marked, however often it's found...
    let mut hidden = vec![false; text.len()];
    plain.mark(&written, &mut hidden);

    for _ in 0..MAX_LEVELS {
        if !plain.text.contains('\\') {
            break;
        }

        plain = plain.unescaped();
        plain.mark(&written, &mut hidden);
    }

    let mut clean = String::with_capacity(text.len());
    let mut at = 0;

    for part in hidden.chunk_by(|one, next| one == next) {
        let end = at + part.len();
        clean.push_str(if part[0] { HIDDEN } else { &text[at..end] });
        at = end;
    }

    clean
}

/// Whether the key that was sent along is anywhere in a file. What's packed inside one can't be seen.
pub fn holds_secret(bytes: &[u8], credential: &Credential) -> bool {
    let (Credential::Bearer(secret) | Credential::Header(_, secret)) = credential else {
        return false;
    };
    let written: BTreeSet<String> = parts(secret).iter().flat_map(|part| ways_to_write(part)).collect();
    let any: Vec<_> = written.iter().map(|written| regex::escape(written)).collect();

    if any.is_empty() {
        return false;
    }

    // Rather no file than one with a key in it...
    let Ok(pattern) = Regex::new(&any.join("|")) else {
        return true;
    };

    if pattern.is_match(bytes) {
        return true;
    }

    let mut text = str::from_utf8(bytes).map(Cow::Borrowed).unwrap_or_default();

    for _ in 0..MAX_LEVELS {
        if !text.contains('\\') {
            return false;
        }

        text = Cow::Owned(unescape(&text));

        if pattern.is_match(text.as_bytes()) {
            return true;
        }
    }

    false
}

/// What the escapes of JSON in a text stand for, one level of them.
pub fn unescape(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut rest = text;

    while let Some(at) = rest.find('\\') {
        plain.push_str(&rest[..at]);
        let (c, bytes) = escaped(&rest[at..]).unwrap_or(('\\', 1));
        plain.push(c);
        rest = &rest[at + bytes..];
    }

    plain.push_str(rest);

    plain
}

/// What an answer says, whichever way its letters are written.
struct Plain {
    text: String,
    /// Where each byte of it comes from in the answer, and where that ends. Empty if they're the same.
    starts: Vec<u32>,
}

impl Plain {
    /// Where a byte of it comes from in the answer.
    fn start(&self, at: usize) -> u32 {
        let same = || u32::try_from(at).expect("an answer is a few megabytes");

        self.starts.get(at).copied().unwrap_or_else(same)
    }

    /// Mark where any of these is in the answer.
    fn mark(&self, written: &BTreeSet<String>, hidden: &mut [bool]) {
        let start = |at: usize| self.start(at) as usize;

        for written in written {
            took(self.text.len());

            for (at, _) in self.text.match_indices(written) {
                hidden[start(at)..start(at + written.len())].fill(true);
            }
        }
    }

    /// JSON can write any letter as `\u002b`, also in a name, and JSON in a text of that as `\\u002b`.
    /// This is what they stand for, one level at a time.
    fn unescaped(&self) -> Self {
        let mut text = String::with_capacity(self.text.len());
        let mut starts = Vec::with_capacity(self.text.len() + 1);
        let mut at = 0;
        took(self.text.len());

        while let Some(c) = self.text[at..].chars().next() {
            let (c, bytes) = escaped(&self.text[at..]).unwrap_or((c, c.len_utf8()));
            let start = self.start(at);
            text.push(c);
            starts.extend(std::iter::repeat_n(start, c.len_utf8()));
            at += bytes;
        }

        starts.push(self.start(at));

        Self { text, starts }
    }
}

/// The letter that an escape at the start of a text stands for, and how long the escape is.
fn escaped(text: &str) -> Option<(char, usize)> {
    let text = text.strip_prefix('\\')?;

    match text.chars().next()? {
        c @ ('"' | '\\' | '/') => Some((c, 2)),
        'n' => Some(('\n', 2)),
        'r' => Some(('\r', 2)),
        't' => Some(('\t', 2)),
        'u' => {
            let first = code(text)?;

            if let Some(c) = char::from_u32(first) {
                return Some((c, 6));
            }

            // Two make one letter that's further back...
            let second = code(text.get(5..)?.strip_prefix('\\')?)?;
            let c = char::decode_utf16([u16::try_from(first).ok()?, u16::try_from(second).ok()?])
                .next()?
                .ok()?;

            Some((c, 12))
        }
        _ => None,
    }
}

/// Read `u002b`.
fn code(text: &str) -> Option<u32> {
    let digits = text.strip_prefix('u')?.get(..4)?;
    let is_hex = digits.chars().all(|c| c.is_ascii_hexdigit());

    is_hex.then(|| u32::from_str_radix(digits, 16).ok())?
}

/// The key, and what in it would do as well.
fn parts(secret: &str) -> Vec<String> {
    // As in `Basic abc`, where the second part is what matters...
    let bare = secret.rsplit(' ').next().unwrap_or(secret);
    let mut parts = vec![secret.to_owned(), bare.to_owned()];
    let is_basic = secret
        .get(..6)
        .is_some_and(|start| start.eq_ignore_ascii_case("basic "));

    if is_basic
        && let Ok(login) = STANDARD_NO_PAD.decode(bare.trim_end_matches('='))
        && let Ok(login) = String::from_utf8(login)
    {
        parts.extend(login.split_once(':').map(|(_, password)| password.to_owned()));
        parts.push(login);
    }

    parts.retain(|part| part.chars().count() >= MIN_SECRET_CHARS);

    parts
}

fn ways_to_write(part: &str) -> Vec<String> {
    let json = json!(part).to_string();
    let json = json[1..json.len() - 1].to_owned();
    // The start of a longer text looks the same, up to the last few letters...
    let whole = part.len() / 3 * 4;
    let mut ways = vec![part.to_owned(), json.replace('/', "\\/"), json];

    for base64 in [STANDARD.encode(part), URL_SAFE_NO_PAD.encode(part)] {
        ways.push(base64[..whole].to_owned());
        ways.push(base64.trim_end_matches('=').to_owned());
        ways.push(base64);
    }

    for plain in ["-._~", "-._", "-._~!'()*"] {
        let encoded = encode(part, plain);
        let lower = lower_escapes(&encoded);

        for encoded in [encoded, lower] {
            ways.push(encoded.replace("%20", "+"));
            ways.push(encoded);
        }
    }

    ways
}

/// Turn `%2F` into `%2f`.
fn lower_escapes(text: &str) -> String {
    let mut left = 0;

    text.chars()
        .map(|c| match (c, left) {
            ('%', _) => {
                left = 2;
                c
            }
            (_, 0) => c,
            _ => {
                left -= 1;
                c.to_ascii_lowercase()
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use base64::engine::general_purpose::{STANDARD_NO_PAD, URL_SAFE};

    use super::*;
    use crate::services::api::steps::steps_of;

    fn cleaned(credential: &Credential, text: &str) -> String {
        without_secret(text.to_owned(), credential)
    }

    #[test]
    fn a_key_is_taken_out_however_it_is_written() {
        let key = "s3cret/key+with \"signs\"~";
        let hidden = "[your owner's key]";

        for written in [
            key.to_owned(),
            STANDARD.encode(key),
            STANDARD_NO_PAD.encode(key),
            URL_SAFE.encode(key),
            "s3cret%2Fkey%2Bwith%20%22signs%22~".to_owned(),
            "s3cret%2fkey%2bwith%20%22signs%22%7e".to_owned(),
            "s3cret%2Fkey%2Bwith+%22signs%22%7E".to_owned(),
            r#"s3cret/key+with \"signs\"~"#.to_owned(),
            r#"s3cret\/key+with \"signs\"~"#.to_owned(),
        ] {
            let read = cleaned(&Credential::Bearer(key.to_owned()), &format!("<{written}>"));
            assert_eq!(read, format!("<{hidden}>"), "{written}");
        }

        // As the start of a name and password...
        let read = cleaned(&Credential::Bearer(key.to_owned()), &STANDARD.encode(format!("{key}:")));
        assert!(read.starts_with(hidden) && read.len() < hidden.len() + 10, "{read}");
    }

    #[test]
    fn a_key_with_its_letters_escaped_is_taken_out() {
        let key = "s3cret+with/signs==é𝄞";
        let everything: String = key.encode_utf16().map(|unit| format!("\\u{unit:04X}")).collect();
        let some = r"s3cret\u002Bwith\/signs\u003d\u003d\u00e9\ud834\udd1e".to_owned();
        let inside = |text: &str| json!(text).to_string().trim_matches('"').to_owned();
        let in_a_text = inside(&some);
        let twice = inside(&in_a_text);

        for written in [everything, some, in_a_text, twice] {
            let answer = format!(r#"{{ "a\u002b{written}": ["\u002b{written}\n", 1], "c": "\\d\u00"#);
            let read = cleaned(&Credential::Bearer(key.to_owned()), &answer);
            let expected = format!(r#"{{ "a\u002b{HIDDEN}": ["\u002b{HIDDEN}\n", 1], "c": "\\d\u00"#);

            assert_eq!(read, expected, "{written}");
        }

        // What isn't a key stays as it was written...
        let other = r#"{ "a\u002b": "\ud834 \u12 \x \"#;
        assert_eq!(cleaned(&Credential::Bearer(key.to_owned()), other), other);
    }

    #[test]
    fn countless_keys_are_taken_out_at_once() {
        let answer = r#""s3cret\u002Bkey","#.repeat(200_000);
        let (read, taken) = steps_of(|| cleaned(&Credential::Bearer("s3cret+key".to_owned()), &answer));

        // Once for each way to write it and each level, however many there are...
        assert!(taken < 20 * answer.len(), "{taken} steps");
        assert_eq!(read, format!("\"{HIDDEN}\",").repeat(200_000));
    }

    #[test]
    fn an_answer_full_of_a_short_key_takes_little() {
        let answer = "abcdef".repeat(700_000) + &"\\".repeat(16);
        let (read, taken) = steps_of(|| cleaned(&Credential::Bearer("abcdef".to_owned()), &answer));

        // Read for each of the two ways to write it and once to go a level deeper, on four levels...
        assert!(taken <= 12 * answer.len(), "{taken} steps");
        assert_eq!(read, format!("{HIDDEN}{}", "\\".repeat(16)));
    }

    #[test]
    fn a_key_is_found_in_a_file() {
        let holds = |key: &str, bytes: &[u8]| holds_secret(bytes, &Credential::Bearer(key.to_owned()));
        let written = STANDARD.encode("s3cret+key");

        assert!(holds("s3cret+key", b"%PDF-1.7 \xff\xfe s3cret+key \xff"));
        assert!(holds("s3cret+key", format!("\u{0}{written}").as_bytes()));
        assert!(holds("s3cret+key", br#"a,"s3cret\\u002bkey""#));
        assert!(!holds("s3cret+key", b"%PDF-1.7 \xff s3cret-key"));
        assert!(!holds("abc", b"abc"));
        assert!(!holds_secret(b"anything", &Credential::None));
    }

    #[test]
    fn a_password_is_a_key_too() {
        let sent = format!("Basic {}", STANDARD.encode("rex:p@ss word:1"));
        let credential = Credential::Header("authorization".to_owned(), sent.clone());

        for written in [
            sent.as_str(),
            &sent[6..],
            "p@ss word:1",
            "p%40ss%20word%3A1",
            &STANDARD.encode("p@ss word:1"),
        ] {
            let read = cleaned(&credential, &format!("rex {written}."));
            assert_eq!(read, "rex [your owner's key].", "{written}");
        }

        assert_eq!(cleaned(&credential, "rex:p@ss word:1"), "[your owner's key]");
        assert_eq!(cleaned(&Credential::Bearer("abc".to_owned()), "abc"), "abc");
    }
}
