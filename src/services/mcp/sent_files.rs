//! Files that connected apps send, in an answer or behind a link in one. Their names and what's in them are a
//! stranger's, so nothing here opens one.

use std::sync::LazyLock;

use base64::alphabet;
use base64::engine::{DecodePaddingMode, Engine, GeneralPurpose, GeneralPurposeConfig};
use laravel::http::client::reqwest::Url;
use percent_encoding::percent_decode_str;
use regex::Regex;
use serde::Deserialize;

use crate::actions::uploads::safe_name;

/// `name="value"` or `name=value`, after a semicolon.
static PARAMETER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#";\s*([A-Za-z*]+)\s*=\s*(?:"((?:[^"\\]|\\.)*)"|([^;"]*))"#).expect("the pattern is valid")
});
static ESCAPED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\(.)").expect("the pattern is valid"));

/// Servers don't agree on whether there's `=` at the end.
const ANY_PADDING: GeneralPurposeConfig =
    GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent);
const STANDARD: GeneralPurpose = GeneralPurpose::new(&alphabet::STANDARD, ANY_PADDING);
pub(super) const URL_SAFE: GeneralPurpose = GeneralPurpose::new(&alphabet::URL_SAFE, ANY_PADDING);

/// A file that came with an answer.
#[derive(Debug, PartialEq, Eq)]
pub struct SentFile {
    /// Safe to use for a file, and never a path.
    pub name: String,
    pub bytes: Result<Vec<u8>, Unsent>,
}

/// Why there's only the name of a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsent {
    TooLarge,
    /// The key it was asked for with is in it, and a file can't be cleaned like text.
    HasKey,
}

impl Unsent {
    pub fn why(self) -> &'static str {
        match self {
            Self::TooLarge => "It's too large for your computer, which takes up to 25 MB.",
            Self::HasKey => "It has your owner's key for this app in it, so it wasn't saved. Tell them.",
        }
    }
}

/// What Google Drive answers with when it's asked for a file, all of it as text.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Download {
    title: String,
    mime_type: String,
    content: String,
}

impl SentFile {
    /// One in Base64. Its name gets an ending if it has none, because that's what programs go by.
    pub(super) fn read(name: &str, kind: &str, data: &str) -> Option<Self> {
        let bytes = STANDARD.decode(data.trim()).ok()?;

        Some(Self::of(name, kind, bytes))
    }

    fn of(name: &str, kind: &str, bytes: Vec<u8>) -> Self {
        let name = safe_name(name);
        let ending = infer::get(&bytes)
            .map(|found| found.extension())
            .or_else(|| ending_of(kind));
        let name = match ending {
            Some(ending) if !has_ending(&name) => format!("{name}.{ending}"),
            _ => name,
        };

        Self { name, bytes: Ok(bytes) }
    }

    /// One that a server embedded, which it only names by an address.
    pub(super) fn embedded(uri: &str, kind: &str, data: &str) -> Option<Self> {
        Self::read(&name_in(uri).unwrap_or_else(unnamed), kind, data)
    }

    /// One that is a whole answer over HTTP, named by its `Content-Disposition` or else by its address, if that
    /// says anything.
    pub fn answered(disposition: Option<&str>, address: Option<&str>, kind: &str, bytes: Vec<u8>) -> Self {
        let name = disposition
            .and_then(name_given)
            .or_else(|| address.and_then(name_in))
            .unwrap_or_else(unnamed);

        Self::of(&name, &kind.to_ascii_lowercase(), bytes)
    }

    pub(super) fn downloaded(answer: &str) -> Option<Self> {
        let file: Download = serde_json::from_str(answer).ok()?;

        Self::read(&file.title, &file.mime_type, &file.content)
    }
}

fn unnamed() -> String {
    "file".to_owned()
}

/// The last part of an address. Without a path, that would be a host or a whole `data:` address.
fn name_in(address: &str) -> Option<String> {
    let path = address.split(['?', '#']).next().unwrap_or_default();
    let name = Url::parse(address)
        .is_ok_and(|url| !url.cannot_be_a_base() && url.path() != "/")
        .then(|| path.trim_end_matches('/').rsplit('/').next())??;

    Some(percent_decode_str(name).decode_utf8_lossy().into_owned())
}

/// The name in a `Content-Disposition`, such as `attachment; filename="a.pdf"`. The one with a `*` can have any
/// letter, so it wins.
pub fn name_given(disposition: &str) -> Option<String> {
    let given: Vec<_> = PARAMETER.captures_iter(disposition).collect();
    let find = |name: &str| {
        let found = given.iter().find(|found| found[1].eq_ignore_ascii_case(name))?;
        let value = found.get(2).or_else(|| found.get(3))?.as_str();

        Some((value, found.get(2).is_some()))
    };
    // As in `UTF-8''an%20invoice.pdf`...
    let extended = find("filename*").and_then(|(value, _)| {
        let name = value.splitn(3, '\'').nth(2)?;

        Some(percent_decode_str(name).decode_utf8().ok()?.into_owned())
    });

    extended
        .or_else(|| {
            let (value, is_quoted) = find("filename")?;

            Some(if is_quoted {
                ESCAPED.replace_all(value, "$1").into_owned()
            } else {
                value.trim().to_owned()
            })
        })
        .filter(|name| !name.is_empty())
}

fn has_ending(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, ending)| {
        (1..=5).contains(&ending.len())
            && ending.chars().all(|c| c.is_ascii_alphanumeric())
            && ending.chars().any(|c| c.is_ascii_alphabetic())
    })
}

/// For what can't be told from the file itself.
fn ending_of(kind: &str) -> Option<&'static str> {
    Some(match kind.split(';').next().unwrap_or_default().trim() {
        "text/plain" => "txt",
        "text/csv" => "csv",
        "text/markdown" => "md",
        "text/html" => "html",
        "application/json" => "json",
        "image/svg+xml" => "svg",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(name: &str, kind: &str, bytes: &[u8]) -> String {
        SentFile::of(name, kind, bytes.to_vec()).name
    }

    #[test]
    fn a_name_is_safe_and_says_what_it_is() {
        assert_eq!(
            name("../../etc/passwd.pdf", "application/pdf", b"%PDF-1.7"),
            "passwd.pdf"
        );
        assert_eq!(name("Q3 v1.2", "application/pdf", b"%PDF-1.7"), "Q3 v1.2.pdf");
        assert_eq!(name("plan", "text/csv; charset=utf-8", b"a,b"), "plan.csv");
        assert_eq!(name("..", "", b"?"), "file");
    }

    #[test]
    fn an_answered_file_goes_by_what_its_server_calls_it() {
        let named =
            |given| SentFile::answered(given, Some("https://a.test/dl/7%20b?sig=x"), "", b"%PDF-1.7".into()).name;

        assert_eq!(named(None), "7 b.pdf");
        assert_eq!(named(Some("attachment")), "7 b.pdf");
        assert_eq!(named(Some("attachment; filename=\"\"")), "7 b.pdf");
        assert_eq!(named(Some("attachment; filename=report.pdf; size=9")), "report.pdf");
        assert_eq!(named(Some(r#"attachment; filename="a; \"b\".pdf""#)), "a; \"b\".pdf");
        assert_eq!(named(Some("Attachment;FileName=\"../../.bashrc\"")), "bashrc.pdf");
        assert_eq!(
            named(Some(
                "attachment; filename=\"r.pdf\"; filename*=UTF-8''R%C3%A9sum%C3%A9.pdf"
            )),
            "Résumé.pdf"
        );
        assert_eq!(
            SentFile::answered(None, None, "Text/CSV", b"a,b".into()).name,
            "file.csv"
        );
    }

    #[test]
    fn an_embedded_file_is_named_after_its_address() {
        let named = |uri| SentFile::embedded(uri, "", "JVBERi0xLjc").expect("a file").name;

        assert_eq!(named("file:///home/me/An%20invoice.pdf?v=2"), "An invoice.pdf");
        assert_eq!(named("file:///a/..%2F..%2Fpasswd"), "passwd.pdf");
        assert_eq!(named("https://files.test"), "file.pdf");
        assert_eq!(named("data:application/pdf,abc"), "file.pdf");
        assert_eq!(named("no address"), "file.pdf");
        assert!(SentFile::embedded("file:///a.pdf", "", "not base64!").is_none());
    }
}
