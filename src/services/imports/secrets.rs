//! Finds what looks like a key or a password in a text, to leave it out. It can't know them all, so the
//! page still asks people to look.

use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

/// What stands where one was.
pub const LEFT_OUT: &str = "[left out]";

/// How the keys of well-known services look, wherever they are.
static KEYS: LazyLock<Regex> = LazyLock::new(|| {
    let pattern = r"(?x)
        -----BEGIN\ [A-Z\ ]*PRIVATE\ KEY(?:\ BLOCK)?-----(?s:.*?)(?:-----END\ [A-Z\ ]*PRIVATE\ KEY(?:\ BLOCK)?-----|\z)
        | \b(?:sk|rk|pk)[-_][A-Za-z0-9_-]{16,}
        | \bgh[a-z]_[A-Za-z0-9]{20,}
        | \bgithub_pat_[A-Za-z0-9_]{20,}
        | \bglpat-[A-Za-z0-9_.-]{16,}
        | \bxai-[A-Za-z0-9]{20,}
        | \bxox[a-z]-[A-Za-z0-9-]{10,}
        | \bxapp-[A-Za-z0-9-]{10,}
        | \b(?:AKIA|ASIA)[A-Z0-9]{16}\b
        | \bAIza[A-Za-z0-9_-]{30,}
        | \bya29\.[A-Za-z0-9_-]{20,}
        | \bGOCSPX-[A-Za-z0-9_-]{16,}
        | \b(?:hf|npm|gsk|dop_v1|shpat|shpss|ntn|secret|whsec|lin_api|lin_oauth|re|figd|pat|r8|tvly)[_-]
            [A-Za-z0-9_-]*[0-9][A-Za-z0-9_-]{10,}
        | \bSG\.[A-Za-z0-9_-]{16,}\.[A-Za-z0-9_-]{16,}
        | \beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}(?:\.[A-Za-z0-9_-]*)?
        | \b[0-9]{8,10}:[A-Za-z0-9_-]{35}\b
        | https?://hooks\.(?:slack|zapier)\.com/[^\s<>)\x22']+
        | https?://(?:[a-z]+\.)?discord(?:app)?\.com/api/webhooks/[^\s<>)\x22']+";

    Regex::new(pattern).expect("the pattern is valid")
});

/// A password in an address, and what says who asks at the end of one.
static IN_ADDRESSES: LazyLock<Regex> = LazyLock::new(|| {
    let pattern = r"(?xi)
        [a-z][a-z0-9+.-]*://[^/\s:@]*:(?<password>[^@\s/]+)@
        | [?&\#](?:[a-z0-9_-]*(?:key|token|secret|password|signature)|sig|auth|code)=(?<value>[^&\s\#<>\x22')]{6,})";

    Regex::new(pattern).expect("the pattern is valid")
});

/// A name for a secret, and what it's said to be.
static SAID: LazyLock<Regex> = LazyLock::new(|| {
    let pattern = r"(?xi)
        (?:
            (?<open>\b[\w-]*(?:password|passwort|passwd|passphrase|passcode|pwd)|\bpin(?:[\ ]code)?)
            | \b[\w-]*(?:secret|token|(?:api|access|auth|private|secret|signing|encryption|service)[\ _-]?key
                | credential|cookie|authorization)
        )
        (?:[\ ]?\([^)\n]{0,40}\))?
        [\x22'`*_]*
        (?<sign>[\ \t]*(?:=>|->|[:=])[\ \t]*|[\ \t]+is[:\ \t]+)
        [*_]*
        (?:
            \x22(?<double>[^\x22\n]+)\x22
            | '(?<single>[^'\n]+)'
            | `(?<tick>[^`\n]+)`
            | (?<scheme>(?:bearer|basic|token|bot)[\ ]+)?(?<bare>[^\s\x22'`]+)(?<rest>[^\n]*)
        )";

    Regex::new(pattern).expect("the pattern is valid")
});

static BEARER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:bearer|basic)[ \t]+(?<value>[A-Za-z0-9._~+/=-]{12,})").expect("the pattern is valid")
});

/// Many letters and numbers in a row that spell nothing.
static LONG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[A-Za-z0-9_+=-]{32,}").expect("the pattern is valid"));

/// Leave out whatever looks like a key or a password. Returns how many there were.
pub fn leave_out(text: &mut String) -> usize {
    let mut found: Vec<Range<usize>> = KEYS.find_iter(text).map(|key| key.range()).collect();

    for address in IN_ADDRESSES.captures_iter(text) {
        found.extend(
            ["password", "value"]
                .iter()
                .filter_map(|name| address.name(name))
                .filter(|value| !is_placeholder(value.as_str()))
                .map(|value| value.range()),
        );
    }

    found.extend(
        BEARER
            .captures_iter(text)
            .filter_map(|bearer| bearer.name("value"))
            .filter(|value| is_mixed(value.as_str()))
            .map(|value| value.range()),
    );
    found.extend(said(text));
    found.extend(
        LONG.find_iter(text)
            // Part of an address, such as the ID of a document...
            .filter(|long| !text[..long.start()].ends_with(['/', '.', '=', '#']))
            .filter(|long| is_random(long.as_str()))
            .map(|long| long.range()),
    );

    let found = joined(found);

    for range in found.iter().rev() {
        text.replace_range(range.clone(), LEFT_OUT);
    }

    found.len()
}

/// What a text says a password, a key or something like that is.
fn said(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut at = 0;

    while let Some(one) = SAID.captures_at(text, at) {
        let is_password = one.name("open").is_some();
        let is_set = one.name("sign").is_some_and(|sign| !sign.as_str().contains("is"));
        let quoted = ["double", "single", "tick"].iter().find_map(|name| one.name(name));
        // What comes after a bare one may say the next...
        at = one
            .name("bare")
            .map_or(one.get_match().end(), |bare| bare.end())
            .max(one.get_match().start() + 1);

        let value = if let Some(quoted) = quoted {
            let is_one = is_password && is_set || is_mixed(quoted.as_str());

            is_one.then(|| quoted.range())
        } else {
            one.name("bare").and_then(|bare| {
                let word = bare.as_str().trim_end_matches(['.', ',', ';', ')', ']', '}', '*', '_']);
                let is_alone = one
                    .name("rest")
                    .is_none_or(|rest| rest.as_str().trim_matches([' ', '\t', '|', '*', '_', '.']).is_empty());
                let is_number = word.chars().all(|char| char.is_ascii_digit());
                let whole = bare.start()..bare.start() + word.len();

                if word.is_empty() {
                    None
                } else if is_password && is_set {
                    // It can be a few words, so the rest of the line goes too...
                    let end = one.name("rest").map_or(whole.end, |rest| rest.end());

                    Some(bare.start()..if is_mixed(word) || is_alone { whole.end } else { end })
                } else {
                    let is_one = if is_number {
                        is_password && word.len() >= 4
                    } else {
                        is_mixed(word) || is_set && is_alone && word.len() >= 8
                    };

                    is_one.then_some(whole)
                }
            })
        };

        found.extend(value.filter(|range| !is_placeholder(&text[range.clone()])));
    }

    found
}

/// Ranges in order, with those that touch made one.
fn joined(mut found: Vec<Range<usize>>) -> Vec<Range<usize>> {
    found.sort_by_key(|range| (range.start, range.end));

    let mut joined: Vec<Range<usize>> = Vec::new();

    for range in found {
        match joined.last_mut() {
            Some(last) if range.start < last.end => last.end = last.end.max(range.end),
            _ => joined.push(range),
        }
    }

    joined
}

/// Something that only says where the real one would go.
fn is_placeholder(value: &str) -> bool {
    let value = value.trim().to_lowercase();
    let starts = [
        "$", "<", "{", "%", "[", "...", "…", "your", "os.", "process.", "env.", "env:",
    ];

    starts.iter().any(|start| value.starts_with(start))
        || value
            .chars()
            .all(|char| matches!(char, '*' | 'x' | '.' | '•' | '-' | '_' | '|'))
}

/// No plain word: it has numbers, signs or capitals in the middle.
fn is_mixed(value: &str) -> bool {
    let value = value.trim_matches(|char: char| matches!(char, '.' | ',' | ';' | ':' | '!' | '?' | '(' | ')'));
    let has_number = value.chars().any(|char| char.is_ascii_digit());
    let has_letter = value.chars().any(char::is_alphabetic);
    let has_sign = value.chars().any(|char| "!@#$%^&*+=~?".contains(char));
    let has_capital_inside = value.chars().skip(1).any(char::is_uppercase) && value.chars().any(char::is_lowercase);

    value.chars().count() >= 6 && has_letter && (has_number || has_sign || has_capital_inside)
}

fn is_random(value: &str) -> bool {
    let is_hex = value.chars().all(|char| char.is_ascii_hexdigit()) && value.chars().any(char::is_alphabetic);
    let numbers = value.chars().filter(char::is_ascii_digit).count();
    let has_both_cases =
        value.chars().any(|char| char.is_ascii_uppercase()) && value.chars().any(|char| char.is_ascii_lowercase());
    // Words with dashes between them are a name...
    let longest = value.split(['-', '_']).map(str::len).max().unwrap_or_default();

    numbers >= 3 && longest >= 20 && (is_hex || has_both_cases)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn without(text: &str) -> String {
        let mut text = text.to_owned();
        leave_out(&mut text);

        text
    }

    /// Put together here, so that nothing takes this file for a leak.
    fn key(start: &str) -> String {
        format!("{start}{}", "aB3dE5gH7jK9mN1pQ3sT5vW7xY9z")
    }

    #[test]
    fn leaves_out_keys_of_known_services() {
        for start in [
            "sk-proj-",
            "sk-ant-",
            "sk_live_",
            "ghp_",
            "github_pat_",
            "glpat-",
            "xoxb-1",
            "xai-",
            "hf_",
            "whsec_",
            "ntn_",
            "ya29.",
            "GOCSPX-",
        ] {
            let text = format!("Use {} for it.", key(start));

            assert_eq!(without(&text), "Use [left out] for it.", "{start}");
        }

        for key in [
            format!("AKIA{}", "ABCDEFGH12345678"),
            format!("AIza{}", "Sy0123456789abcdefghijklmnopqrstuv"),
            format!("123456789:{}", "AAabcdefghijklmnopqrstuvwxyz0123456"),
            format!("https://hooks.slack.com/{}", "services/T0/B0/abc"),
            format!("eyJhbGciOiJI.{}.abc", "eyJzdWIiOiIx"),
        ] {
            assert_eq!(without(&format!("Use {key} for it.")), "Use [left out] for it.");
        }
    }

    #[test]
    fn leaves_out_whole_private_keys() {
        let text = format!(
            "Before\n-----BEGIN RSA {}-----\nabc\ndef\n-----END RSA PRIVATE KEY-----\nafter",
            "PRIVATE KEY"
        );
        assert_eq!(without(&text), "Before\n[left out]\nafter");

        let cut = format!("Before -----BEGIN {}-----\nabc\ndef", "PRIVATE KEY");
        assert_eq!(without(&cut), "Before [left out]");
    }

    #[test]
    fn leaves_out_what_is_said_to_be_one() {
        for (text, left) in [
            ("Password: hunter", "Password: [left out]"),
            ("password = correct horse battery", "password = [left out]"),
            ("The password is hunter2!", "The password is [left out]"),
            ("**Password**: `tea time`", "**Password**: `[left out]`"),
            (
                "{\"password\": \"tea\", \"user\": \"ann\"}",
                "{\"password\": \"[left out]\", \"user\": \"ann\"}",
            ),
            ("SMTP_PASSWORD=abc\nnext", "SMTP_PASSWORD=[left out]\nnext"),
            ("API key: abc123def", "API key: [left out]"),
            ("MY_API_TOKEN=abcdefgh", "MY_API_TOKEN=[left out]"),
            ("client_secret => 'a1b2c3d4'", "client_secret => '[left out]'"),
            ("PIN: 4821", "PIN: [left out]"),
            (
                "Authorization: Bearer abc.def-12345",
                "Authorization: Bearer [left out]",
            ),
            ("postgres://ann:tea@db/shop", "postgres://ann:[left out]@db/shop"),
            (
                "https://a.example.com/x?user=1&api_key=abcdefg",
                "https://a.example.com/x?user=1&api_key=[left out]",
            ),
            ("It's 0123456789abcdef0123456789abcdef.", "It's [left out]."),
        ] {
            assert_eq!(without(text), left);
        }
    }

    #[test]
    fn keeps_everything_else() {
        for text in [
            "The password is stored in the vault.",
            "Never share a password, token or key.",
            "Keep replies under max_tokens: 100000.",
            "API key: ask Ann for one",
            "OPENAI_API_KEY=$OPENAI_API_KEY",
            "token: <your token>",
            "token = os.environ[\"TOKEN\"]",
            "https://docs.google.com/spreadsheets/d/1AbCdEfGhIjKlMnOpQrStUvWxYz0123456789abcd/edit",
            "Read quarterly-report-for-the-whole-company-2026-q1.",
            "Order 12345678901234567890123456789012",
            "The key is to listen first.",
            "Tokenise it: carefully",
        ] {
            assert_eq!(without(text), text);
        }
    }

    #[test]
    fn counts_each_once() {
        let mut text = format!("token: {} and password: abc", key("ghp_"));

        assert_eq!(leave_out(&mut text), 2);
        assert_eq!(text, "token: [left out] and password: [left out]");
    }
}
