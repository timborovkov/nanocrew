//! What a link to a meeting says, and nothing else that was in it.

use laravel::http::client::reqwest::Url;

use crate::models::Platform;

const TEAMS: [&str; 3] = ["teams.microsoft.com", "teams.cloud.microsoft", "teams.live.com"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub platform: Platform,
    /// The part that says which meeting it is.
    pub code: String,
    /// The link again, with only what it takes to get in.
    pub url: String,
}

/// Read a link, also one in the middle of an invitation's line.
pub fn read(text: &str) -> Option<Link> {
    let start = text.find("https://")?;
    let link = text[start..]
        .split(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | ')' | ']'))
        .next()?;
    let url = Url::parse(link.trim_end_matches(['.', ','])).ok()?;

    if !url.username().is_empty() || url.password().is_some() || url.port().is_some() {
        return None;
    }

    let host = url.host_str()?;
    let parts: Vec<&str> = url.path_segments()?.filter(|part| !part.is_empty()).collect();

    if host == "meet.google.com" {
        return meet(&parts);
    }

    if host == "zoom.us" || host.ends_with(".zoom.us") {
        return zoom(&url, host, &parts);
    }

    TEAMS.contains(&host).then(|| teams(&url, host, &parts)).flatten()
}

fn meet(parts: &[&str]) -> Option<Link> {
    let [code] = parts else { return None };
    let code = code.to_ascii_lowercase();
    let lengths: Vec<usize> = code.split('-').map(str::len).collect();
    let is_code = lengths == [3, 4, 3] && code.chars().all(|c| c.is_ascii_lowercase() || c == '-');

    is_code.then(|| Link {
        platform: Platform::GoogleMeet,
        url: format!("https://meet.google.com/{code}"),
        code,
    })
}

fn zoom(url: &Url, host: &str, parts: &[&str]) -> Option<Link> {
    let code = match parts {
        ["j", code] | ["wc", "join", code] | ["wc", code, "join"] => *code,
        _ => return None,
    };

    (9..=12).contains(&code.len()).then_some(())?;
    code.chars().all(|c| c.is_ascii_digit()).then_some(())?;

    with_secret(url, "pwd", &format!("https://{host}/j/{code}")).map(|url| Link {
        platform: Platform::Zoom,
        code: code.to_owned(),
        url,
    })
}

fn teams(url: &Url, host: &str, parts: &[&str]) -> Option<Link> {
    let (code, address, secret) = match parts {
        ["meet", code] => {
            let is_code = (9..=20).contains(&code.len()) && code.chars().all(|c| c.is_ascii_digit());

            is_code.then_some(())?;
            ((*code).to_owned(), format!("https://{host}/meet/{code}"), "p")
        }
        // A thread, and after it which message there, which is always the first...
        ["l", "meetup-join", thread, ..] => {
            let code = decoded(thread)?;
            let is_thread = code.starts_with("19:meeting_")
                && code.ends_with("@thread.v2")
                && code.len() <= 200
                && code.chars().all(|c| c.is_ascii_alphanumeric() || ":_-@.".contains(c));

            is_thread.then_some(())?;

            let mut address = Url::parse(&format!("https://{host}/l/meetup-join")).ok()?;
            address.path_segments_mut().ok()?.push(&code).push("0");

            (code, address.to_string(), "context")
        }
        _ => return None,
    };

    with_secret(url, secret, &address).map(|url| Link {
        platform: Platform::Teams,
        code,
        url,
    })
}

fn decoded(part: &str) -> Option<String> {
    let url = Url::parse(&format!("https://nowhere/?part={part}")).ok()?;

    url.query_pairs().next().map(|(_, value)| value.into_owned())
}

/// Take along the one thing from the end of a link that's needed to get in.
fn with_secret(from: &Url, name: &str, address: &str) -> Option<String> {
    let mut url = Url::parse(address).ok()?;

    if let Some((_, secret)) = from.query_pairs().find(|(key, _)| key == name)
        && !secret.is_empty()
        && secret.len() <= 1_000
    {
        url.query_pairs_mut().append_pair(name, &secret);
    }

    Some(url.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_from_invitations_are_read() {
        for (text, platform, code, url) in [
            (
                "Join: https://meet.google.com/ABC-defg-hij?authuser=0&hs=122.",
                Platform::GoogleMeet,
                "abc-defg-hij",
                "https://meet.google.com/abc-defg-hij",
            ),
            (
                "https://us02web.zoom.us/j/81234567890?pwd=a1B2.1&uname=Ada#success",
                Platform::Zoom,
                "81234567890",
                "https://us02web.zoom.us/j/81234567890?pwd=a1B2.1",
            ),
            (
                "<https://zoom.us/wc/join/123456789>",
                Platform::Zoom,
                "123456789",
                "https://zoom.us/j/123456789",
            ),
            (
                "https://teams.microsoft.com/meet/397421056486982?p=X8hc",
                Platform::Teams,
                "397421056486982",
                "https://teams.microsoft.com/meet/397421056486982?p=X8hc",
            ),
            (
                "https://teams.microsoft.com/l/meetup-join/19%3ameeting_YWJj%40thread.v2/0?context=%7b%22Tid%22%3a%221%22%7d",
                Platform::Teams,
                "19:meeting_YWJj@thread.v2",
                "https://teams.microsoft.com/l/meetup-join/19:meeting_YWJj@thread.v2/0?context=%7B%22Tid%22%3A%221%22%7D",
            ),
        ] {
            let link = read(text).unwrap_or_else(|| panic!("{text}"));

            assert_eq!(
                (link.platform, link.code.as_str(), link.url.as_str()),
                (platform, code, url)
            );
        }
    }

    #[test]
    fn anything_else_is_no_meeting() {
        for text in [
            "",
            "meet.google.com/abc-defg-hij",
            "http://meet.google.com/abc-defg-hij",
            "https://meet.google.com/landing",
            "https://meet.google.com/abc-defg-hij/more",
            "https://meet.google.com.evil.test/abc-defg-hij",
            "https://evilzoom.us/j/81234567890",
            "https://zoom.us/j/812",
            "https://zoom.us/rec/share/81234567890",
            "https://ada:secret@zoom.us/j/81234567890",
            "https://zoom.us:8443/j/81234567890",
            "https://teams.microsoft.com/l/channel/19%3aabc%40thread.v2/General",
            "https://teams.microsoft.com/meet/abc",
        ] {
            assert_eq!(read(text), None, "{text}");
        }
    }
}
