//! Files in a tool's answer. Their names and what's in them are a stranger's, so nothing here opens one.

use base64::alphabet;
use base64::engine::{DecodePaddingMode, Engine, GeneralPurpose, GeneralPurposeConfig};
use laravel::http::client::reqwest::Url;
use percent_encoding::percent_decode_str;
use serde::Deserialize;

use crate::actions::uploads::safe_name;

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
    /// Nothing if it's too large.
    pub bytes: Option<Vec<u8>>,
}

/// What Google Drive answers with when it's asked for a file, all of it as text.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Download {
    #[serde(rename = "id")]
    _id: String,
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

        Self {
            name,
            bytes: Some(bytes),
        }
    }

    /// One that a server embedded, which it only names by an address.
    pub(super) fn embedded(uri: &str, kind: &str, data: &str) -> Option<Self> {
        let path = uri.split(['?', '#']).next().unwrap_or_default();
        // Without a path, the last part is a host or a whole `data:` address...
        let name = Url::parse(uri)
            .is_ok_and(|url| !url.cannot_be_a_base() && url.path() != "/")
            .then(|| path.trim_end_matches('/').rsplit('/').next())
            .flatten()
            .unwrap_or("file");

        Self::read(&percent_decode_str(name).decode_utf8_lossy(), kind, data)
    }

    pub(super) fn downloaded(answer: &str) -> Option<Self> {
        let file: Download = serde_json::from_str(answer).ok()?;

        Self::read(&file.title, &file.mime_type, &file.content)
    }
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
