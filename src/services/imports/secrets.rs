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
        | \bkey-[0-9a-f]{32}\b
        | \bdapi[0-9a-f]{32}
        | \bsbp_[0-9a-f]{40}
        | \bAGE-SECRET-KEY-1[A-Z0-9]{20,}
        | \b1//0[A-Za-z0-9_-]{20,}
        | https?://calendar\.google\.com/calendar/ical/[^\s<>)\x22']+/private-[^\s<>)\x22']+
        | https?://outlook\.(?:live|office|office365)\.com/owa/calendar/[^\s<>)\x22']+
        | (?:webcal|https?)://p[0-9]+-(?:caldav|calendars|calendarws)\.icloud\.com/published/[^\s<>)\x22']+
        | https?://hooks\.(?:slack|zapier)\.com/[^\s<>)\x22']+
        | https?://(?:[a-z]+\.)?discord(?:app)?\.com/api/webhooks/[^\s<>)\x22']+
        | https?://(?:[a-z0-9-]+\.webhook\.office\.com|outlook\.office(?:365)?\.com/webhook)/[^\s<>)\x22']+";

    Regex::new(pattern).expect("the pattern is valid")
});

/// A password in an address or a command, and what says who asks at the end of an address.
static IN_ADDRESSES: LazyLock<Regex> = LazyLock::new(|| {
    let pattern = r"(?xi)
        [a-z][a-z0-9+.-]*://[^/\s:@]*:(?<password>[^@\s/]+)@
        | [?&\#](?:[a-z0-9_-]*(?:key|token|secret|password|signature)|sig|auth|code)=(?<value>[^&\s\#<>\x22')]{6,})
        | \s(?:-u|--user)[=\ ]+[\x22']?(?<who>[^\s:\x22']+):(?<user>[^\s\x22']+)";

    Regex::new(pattern).expect("the pattern is valid")
});

/// A name and a password behind it, as people note them down.
static LOGIN: LazyLock<Regex> = LazyLock::new(|| {
    let pattern = r"(?i)\b(?:logins?|log-in|zugang|zugangsdaten|credentials?)[^\S\n]*[:=][^\S\n]*(?<who>[^\s/|]+)(?<between>[^\S\n]*[/|][^\S\n]*)(?<value>[^\s/|]+)[^\S\n]*(?:$|[\n.,;)|])";

    Regex::new(pattern).expect("the pattern is valid")
});

/// What the words that open a wallet come after.
static SEED: LazyLock<Regex> = LazyLock::new(|| {
    let pattern = r"(?i)\b(?:seed|recovery|mnemonic|wallet|backup)\b[^\n:=]{0,40}(?:[:=]|\bis\b|\n)";

    Regex::new(pattern).expect("the pattern is valid")
});

/// How many words open a wallet.
const SEEDS: [usize; 5] = [12, 15, 18, 21, 24];
/// Words of sentences, which are never among them.
const NEVER_SEEDS: [&str; 9] = ["and", "are", "but", "for", "not", "the", "was", "with", "your"];

/// A name for a secret, and what it's said to be.
static SAID: LazyLock<Regex> = LazyLock::new(|| {
    let pattern = r"(?xi)
        (?:
            (?<open>\b[\w-]*(?:password|passwort|kennwort|passwd|passphrase|passcode|pwd|contraseña|contrasena|wachtwoord)
                |\b(?:mot\ de\ passe|senha)
                |(?<short>\bpass|\b(?:[\w-]*[_-])?pw|(?<pin>\bpin(?:[\ ]code)?)))
            | \b(?:[\w-]*[_-])?session[\ _-]?id
            | \b(?:[\w-]*[_\ -])?(?:schlüssel|schluessel)
            | \b[\w-]*(?:password|secret|token|(?:api|access|auth|private|secret|signing|encryption|service)[\ _-]?key
                | credential|cookie|authorization)s?
        )
        (?:[\ ]?\([^)\n]{0,40}\))?
        [\x22'`*_]*
        (?<sign>
            (?<about>[\ ](?:for|of|to|für|fürs|vom|von|zum|zur|para|del|de|pour)[\ ][^\n:=.,;!?]{1,40}?
                (?:(?<told>[^\S\n]*[:=：＝][^\S\n]*)|[^\S\n]+(?:is[t]?|lautet|es|est)[:\s]+))
            | (?<set>[^\S\n]*(?:=>|->|[:=：＝])[^\S\n]*)
            | [^\S\n]+(?:is[t]?|lautet|es|est)[:\s]+
            | (?<beside>[^\S\n]*(?:[:=：＝][*_]*[^\S\n]*)?(?:\n(?:[^\S\n]|[*_>-]){0,40}|\|[^\S\n]+))
            | (?<space>[^\S\n]+)
        )
        [*_]*
        (?:
            \x22(?<double>[^\x22\n]+)\x22
            | '(?<single>[^'\n]+)'
            | `(?<tick>[^`\n]+)`
            | (?:(?:bearer|basic|token|bot)[\ ]+)?(?<bare>[^\s\x22'`]+)
        )";

    Regex::new(pattern).expect("the pattern is valid")
});

/// What only says where the real one would go.
static PLACEHOLDER: LazyLock<Regex> = LazyLock::new(|| {
    let pattern = r"(?x)^(?:
        \$[A-Z_][A-Z0-9_]* | \$\{[^}]*\}? | \$\([^)]*\)?
        | %[A-Z_][A-Z0-9_]*%
        | <[A-Za-z\ _-]*>? | \{\{?[A-Za-z\ _.-]*\}{0,2} | \[[A-Za-z\ _.-]*\]?
        | (?i:your(?:[\ _-][a-z\ _-]*)?)
        | os\.(?:environ|getenv)\S* | process\.env\S* | env[.:]\S+
        | (?:\.\.\.|…).*
        | [*xX.•|_-]+
    )$";

    Regex::new(pattern).expect("the pattern is valid")
});

/// A number that may be on a card, with or without gaps.
static CARD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b[3-6](?:[ -]?[0-9]){12,18}\b").expect("the pattern is valid"));

/// As long as the secret keys of a large cloud, which can have slashes in them.
static CLOUD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[A-Za-z0-9/+]{40,}").expect("the pattern is valid"));

static BEARER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:bearer|basic)[ \t]+(?<value>[A-Za-z0-9._~+/=-]{12,})").expect("the pattern is valid")
});

/// Many letters and numbers in a row that spell nothing.
static LONG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[A-Za-z0-9_+=-]{32,}").expect("the pattern is valid"));

const KEY: &str = "a key";
const PASSWORD: &str = "a password";

type Found = (Range<usize>, &'static str);

/// Leave out whatever looks like a key or a password. Returns what each of them seems to be.
pub fn leave_out(text: &mut String) -> Vec<&'static str> {
    let mut found: Vec<Found> = KEYS
        .find_iter(text)
        .map(|key| {
            let is_address = ["http", "webcal"].iter().any(|start| key.as_str().starts_with(start));

            (key.range(), if is_address { "a private address" } else { KEY })
        })
        .collect();

    for address in IN_ADDRESSES.captures_iter(text) {
        // The user and group a program runs as...
        let is_account = ["who", "user"]
            .iter()
            .filter_map(|name| address.name(name))
            .any(|part| has_letters(part.as_str()));

        found.extend(
            ["password", "value", "user"]
                .iter()
                .filter_map(|name| Some((address.name(name)?, if *name == "value" { KEY } else { PASSWORD })))
                .filter(|_| address.name("user").is_none() || is_account)
                .filter(|(value, _)| !is_placeholder(value.as_str()))
                .map(|(value, kind)| (value.range(), kind)),
        );
    }

    found.extend(
        BEARER
            .captures_iter(text)
            .filter_map(|bearer| bearer.name("value"))
            .filter(|value| is_mixed(value.as_str()))
            .map(|value| (value.range(), KEY)),
    );
    found.extend(said(text).0);
    found.extend(LOGIN.captures_iter(text).filter_map(|login| {
        let (who, between, value) = (&login["who"], &login["between"], login.name("value")?);
        // Two apps or places are no login, and neither is a page of a site...
        let has_sign = |char: char| char.is_ascii_digit() || "!@#$%^&*+=~?".contains(char);
        let is_page = between.trim().len() == between.len() && who.contains('.') && !who.contains('@');
        let is_one = value.len() >= 4 && value.as_str().contains(has_sign) && !is_page;

        (is_one && !is_placeholder(value.as_str())).then(|| (value.range(), PASSWORD))
    }));
    found.extend(
        SEED.find_iter(text)
            .filter_map(|label| seed(text, label.end()))
            .map(|range| (range, "the words of a wallet")),
    );
    found.extend(
        LONG.find_iter(text)
            // Part of an address, such as the ID of a document...
            .filter(|long| !text[..long.start()].ends_with(['/', '.', '=', '#']))
            .filter(|long| is_random(long.as_str()))
            .map(|long| (long.range(), KEY)),
    );

    found.extend(
        CARD.find_iter(text)
            .filter(|card| is_card(card.as_str()))
            .map(|card| (card.range(), "a card number")),
    );
    found.extend(
        CLOUD
            .find_iter(text)
            .filter(|key| key.len() == 40 && is_jumbled(key.as_str()))
            .map(|key| (key.range(), KEY)),
    );

    let found = joined(found);

    if found.is_empty() {
        return Vec::new();
    }

    let mut clean = String::with_capacity(text.len());
    let mut at = 0;

    for (range, _) in &found {
        clean.push_str(&text[at..range.start]);
        clean.push_str(LEFT_OUT);
        at = range.end;
    }

    clean.push_str(&text[at..]);
    *text = clean;

    found.into_iter().map(|(_, kind)| kind).collect()
}

/// The words of a wallet that start at one place, up to the end of a line.
fn seed(text: &str, start: usize) -> Option<Range<usize>> {
    let (mut first, mut end) = (None, None);
    let mut count = 0;
    let mut at = start;

    // The longest are about half as long...
    for line in cut(&text[start..], 500).split_inclusive('\n') {
        let words = line.split_inclusive([' ', '\t', ',', '\n']);
        let is_empty = line.trim().is_empty();

        if is_empty && first.is_some() {
            break;
        }

        for part in words {
            let word = part.trim_end_matches([' ', '\t', ',', '\n', '\r', '.', ')']);
            // They often have numbers in front, with or without a gap...
            let bare = word.trim_start_matches(|char: char| char.is_ascii_digit() || matches!(char, '.' | ')'));
            let begin = at + word.len() - bare.len();
            at += part.len();

            if bare.is_empty() {
                continue;
            }

            let is_one = (3..=8).contains(&bare.len()) && bare.bytes().all(|char| char.is_ascii_alphabetic());

            if !is_one || NEVER_SEEDS.contains(&bare.to_lowercase().as_str()) {
                return Some(first?..end?);
            }

            count += 1;
            first.get_or_insert(begin);

            if SEEDS.contains(&count) {
                end = Some(begin + bare.len())
                    .filter(|end| is_line_end(&text[*end..]))
                    .or(end);
            }
        }
    }

    Some(first?..end?)
}

fn is_line_end(text: &str) -> bool {
    let rest = text.trim_start_matches([' ', '\t', '.', '\r']);

    rest.is_empty() || rest.starts_with('\n')
}

/// What a text says a password, a key or something like that is, and how many characters it went through to
/// find out.
fn said(text: &str) -> (Vec<Found>, usize) {
    let mut found = Vec::new();
    let mut read = 0;
    let mut at = 0;

    while let Some(one) = SAID.captures_at(text, at) {
        read += one.get_match().end() - at;

        let is_password = one.name("open").is_some();
        // These are ordinary words too...
        let is_short = one.name("short").is_some();
        let is_set = one.name("set").or(one.name("told")).is_some();
        // Such as the one "for the router". More often what follows is about something else...
        let is_about = one.name("about").is_some();
        // Unless it's a field...
        let is_field = one.name("double").is_some() && text[..one.get_match().start()].ends_with('"');
        let is_equal = one.name("set").is_some_and(|sign| sign.as_str().contains(['=', '＝']));
        let quoted = ["double", "single", "tick"].iter().find_map(|name| one.name(name));
        let sign = one.name("sign").map_or(one.get_match().end(), |sign| sign.end());

        let value = if let Some(quoted) = quoted {
            let is_one = is_password && is_set && (!is_short || is_field) || is_mixed(quoted.as_str());

            is_one.then(|| quoted.range())
        } else {
            one.name("bare").and_then(|bare| {
                let word = bare
                    .as_str()
                    .trim_end_matches(['.', ',', ';', ')', ']', '}', '*', '_', '|']);
                let whole = bare.start()..bare.start() + word.len();
                let rest = rest_of_line(&text[bare.end()..]);
                read += rest.len();
                let is_alone = rest.trim_matches([' ', '\t', '|', '*', '_', '.']).is_empty();
                let has_number = word.chars().any(|char| char.is_ascii_digit());

                if word.is_empty() {
                    None
                } else if one.name("space").is_some() {
                    let is_pin = one
                        .name("pin")
                        .is_some_and(|pin| pin.as_str().starts_with("PIN") || is_alone)
                        && (4..=8).contains(&word.len())
                        && word.chars().all(|char| char.is_ascii_digit());

                    if is_pin {
                        return Some(whole);
                    }

                    // The names of models and versions have dashes...
                    let long_enough = is_password || word.len() >= 12 && (!word.contains('-') || has_key_part(word));

                    (has_number && long_enough && is_mixed(word)).then_some(whole)
                } else if is_password && is_set && !is_short {
                    if is_mixed(word) || is_alone {
                        Some(whole)
                    } else if is_about {
                        None
                    } else {
                        // It can be a few words, but a sentence is none...
                        (rest.split_whitespace().count() <= 6).then(|| bare.start()..bare.end() + rest.len())
                    }
                } else if is_password && word.chars().all(|char| char.is_ascii_digit()) {
                    (word.len() >= 4).then_some(whole)
                } else {
                    let long_enough = is_equal && word.len() >= 8 || is_set && word.len() >= 16;
                    let is_one = is_mixed(word) || long_enough && is_alone && has_letters(word);

                    is_one.then_some(whole)
                }
            })
        };

        // What was no secret may be the name of the next one, but it's never read more than once...
        at = match &value {
            Some(value) => value.end,
            None if is_set => one.get_match().end(),
            None => sign,
        }
        .max(one.get_match().start() + 1);

        let kind = if is_password { PASSWORD } else { KEY };

        found.extend(
            value
                .filter(|range| !is_placeholder(&text[range.clone()]))
                .map(|range| (range, kind)),
        );
    }

    (found, read)
}

/// What comes after a word in its line, as far as anyone would write a password.
fn rest_of_line(text: &str) -> &str {
    cut(text, 200).split('\n').next().unwrap_or_default()
}

fn cut(text: &str, limit: usize) -> &str {
    text.char_indices().nth(limit).map_or(text, |(at, _)| &text[..at])
}

/// Whether something with dashes in it is more than words and versions, such as a UUID.
fn has_key_part(word: &str) -> bool {
    word.split('-').any(|part| part.len() >= 8 && is_mixed(part))
}

fn has_letters(word: &str) -> bool {
    word.chars().any(char::is_alphabetic)
}

/// Ranges in order, with those that overlap made one.
fn joined(mut found: Vec<Found>) -> Vec<Found> {
    found.sort_by_key(|(range, _)| (range.start, range.end));

    let mut joined: Vec<Found> = Vec::new();

    for (range, kind) in found {
        match joined.last_mut() {
            Some((last, _)) if range.start < last.end => last.end = last.end.max(range.end),
            _ => joined.push((range, kind)),
        }
    }

    joined
}

fn is_placeholder(value: &str) -> bool {
    PLACEHOLDER.is_match(value.trim())
}

/// Whether the last digit fits the others, as it does on every card.
fn is_card(text: &str) -> bool {
    let digits: Vec<u32> = text.chars().filter_map(|char| char.to_digit(10)).collect();
    let sum: u32 = digits
        .iter()
        .rev()
        .enumerate()
        .map(|(index, digit)| match (index % 2, digit * 2) {
            (0, _) => *digit,
            (_, twice) if twice > 9 => twice - 9,
            (_, twice) => twice,
        })
        .sum();

    sum.is_multiple_of(10)
}

/// Letters and numbers that change all the time, which no path does.
fn is_jumbled(value: &str) -> bool {
    let kind = |char: &u8| {
        (
            char.is_ascii_uppercase(),
            char.is_ascii_lowercase(),
            char.is_ascii_digit(),
        )
    };
    let changes = value
        .as_bytes()
        .windows(2)
        .filter(|pair| kind(&pair[0]) != kind(&pair[1]))
        .count();

    changes >= 16 && value.bytes().any(|char| char.is_ascii_digit())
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
            format!(
                "https://a.webhook.office.com/{}",
                "webhookb2/abc@def/IncomingWebhook/ghi"
            ),
            format!("key-{}", "0123456789abcdef0123456789abcdef"),
            format!("dapi{}", "0123456789abcdef0123456789abcdef"),
            format!("sbp_{}", "0123456789abcdef0123456789abcdef01234567"),
            format!("AGE-SECRET-KEY-1{}", "QPZRY9X8GF2TVDW0S3JN54KHCE6MUA7L"),
            format!("1//0g{}", "AbCdEfGhIjKlMnOpQrStUvWx"),
            format!(
                "https://calendar.google.com/calendar/ical/ann%40example.com/private-{}",
                "0123456789abcdef/basic.ics"
            ),
            format!("webcal://p12-caldav.icloud.com/published/2/{}", "0123456789abcdef"),
            format!("wJalrXUt{}", "nFEMI/K7MDENG9bPxRfi+CYzEXa3PLEk"),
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
            ("Password: $tr0ngP@ss!", "Password: [left out]"),
            ("password=yourdog99!", "password=[left out]"),
            ("Password: %Zx9qwe12", "Password: [left out]"),
            ("password: <Hunter22>", "password: [left out]"),
            ("password:\u{a0}hunter22", "password:\u{a0}[left out]"),
            ("Password： hunter22", "Password： [left out]"),
            ("Password:\nhunter2", "Password:\n[left out]"),
            ("- **Password**\n  hunter2", "- **Password**\n  [left out]"),
            ("| Password | hunter2 |", "| Password | [left out] |"),
            ("Kennwort: Sonne", "Kennwort: [left out]"),
            ("pass: hunter2", "pass: [left out]"),
            (r#""pass": "sonnenblume""#, r#""pass": "[left out]""#),
            ("API key: abcdefghijklmnop", "API key: [left out]"),
            ("curl -u admin:123456 x", "curl -u admin:[left out] x"),
            ("token abc-def123456789", "token [left out]"),
            ("X-Api-Key 3f2504e0-4f89-41d3-9a0c-0305e82c3301", "X-Api-Key [left out]"),
            ("password token: abcdef12", "password token: [left out]"),
            ("credentials: ann:Hunter22x", "credentials: [left out]"),
            (
                "curl -u ann:Hunter22 https://a.example.com",
                "curl -u ann:[left out] https://a.example.com",
            ),
            ("X-Api-Key abcdef123456789", "X-Api-Key [left out]"),
            ("Card 4111 1111 1111 1111, please", "Card [left out], please"),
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
            ("pw: Sommer2024!", "pw: [left out]"),
            (r#""pw": "sonne""#, r#""pw": "[left out]""#),
            ("db_pw=Sommer2024", "db_pw=[left out]"),
            (
                "password for the router: sonnenblume",
                "password for the router: [left out]",
            ),
            (
                "The WiFi password for guests is Sommer2024!",
                "The WiFi password for guests is [left out]",
            ),
            ("Das Passwort lautet Sommer2024", "Das Passwort lautet [left out]"),
            ("Login: anna / blume24", "Login: anna / [left out]"),
            ("Zugang: ann@example.com|sonne!", "Zugang: ann@example.com|[left out]"),
            ("The PIN 4821 opens it", "The PIN [left out] opens it"),
            ("Contraseña: girasol", "Contraseña: [left out]"),
            ("API-Schlüssel: abc123def", "API-Schlüssel: [left out]"),
            (
                "Seed phrase: army van defense carry jealous true garbage claim echo media make crunch",
                "Seed phrase: [left out]",
            ),
            (
                "My recovery phrase\n1. army 2. van 3. defense 4. carry 5. jealous 6. true 7. garbage 8. claim 9. echo \
                 10. media 11. make 12. crunch",
                "My recovery phrase\n1. [left out]",
            ),
            (
                "Wallet seed:\narmy\nvan\ndefense\ncarry\njealous\ntrue\ngarbage\nclaim\necho\nmedia\nmake\ncrunch\n\nBe brief",
                "Wallet seed:\n[left out]\n\nBe brief",
            ),
            ("session_id=a1b2c3d4e5", "session_id=[left out]"),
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
            "Reset the password for a customer: ask Ann first",
            "Login: email / password",
            "Login: GitHub / GitLab",
            "Login: example.com/start2024",
            "Account: Berlin / Hamburg",
            "Account: marketing | sales",
            "Account: Acme/EMEA",
            "Anmeldung: Mo / Di",
            "Recovery: walk each day and drink some water then rest until evening comes around",
            "Recovery: walk every day, drink some water, then rest until evening comes around once more",
            "Backup: photos music mails notes",
            "Login: use the button on the left / right side",
            "Pin 3 posts to the top",
            "Post 2 pw: one on Monday and one on Friday",
            "Our session: Monday at nine",
            "Seed the garden: water it every single morning before the sun gets too strong for it",
            "Reset password: click the link and follow the steps in the mail",
            "password: $DB_PASSWORD",
            "password: ${DB_PASSWORD}",
            "password: your password here",
            "Ask for a password, then go on.",
            "Tokens\n\nCount them first.",
            "First pass: check spelling and grammar.",
            "Second pass: tighten it",
            "- Username\n- Password\n- Email\n- Phone",
            "| Name | Password | Email |",
            "Never share your password\n\nTone\nBe brief",
            "Never share your password\n\nTeam2 decides",
            "Max tokens: unlimited",
            "Authorization: required",
            "Use the token gpt-4-turbo-128k for it",
            "docker run -u 1000:1000",
            "Projects/Shop2024/Reports/Quarter3/Final/Old",
            "Call +49 30 1234567 or order 4111 1111 1111 1112.",
        ] {
            assert_eq!(without(text), text);
        }
    }

    /// Whatever is in a text, none of it is read again and again.
    #[test]
    fn goes_through_a_text_about_once() {
        for part in [
            "pin: a ",
            "pin: 1234\n",
            "token:",
            "token|",
            "token ",
            "password\n",
            "password: \"",
            "-u a:",
            "eyJ",
            "4111 ",
            "-----BEGIN PRIVATE KEY-----",
            "password=your ",
            "password for a ",
            "password for a: b ",
            "login: a / b ",
            "seed army van ",
            "seed: army ",
        ] {
            let mut text = part.repeat(50_000 / part.len());
            let (_, read) = said(&text);

            // The rest of a line is looked at too, up to 200 characters for each...
            assert!(read <= text.len() * 50, "{part:?}: {read}");
            leave_out(&mut text);
        }
    }

    #[test]
    fn counts_each_once() {
        let mut text = format!("token: {} and password: abc", key("ghp_"));

        assert_eq!(leave_out(&mut text), [KEY, PASSWORD]);
        assert_eq!(text, "token: [left out] and password: [left out]");
    }
}
