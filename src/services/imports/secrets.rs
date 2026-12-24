//! Finds what looks like a key or a password in a text, to leave it out. It can't know them all, so the
//! page still asks people to look.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::LazyLock;
use std::time::Instant;

use regex::{Captures, Regex};
use sha2::{Digest, Sha256};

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

/// What stands between a name and a password.
const SLASH: &str = r"[^\S\n]*[/|][^\S\n]*";

/// A name and a password behind it, as people note them down.
static LOGIN: LazyLock<Regex> = LazyLock::new(|| {
    let labels = "logins?|log-in|zugang|zugangsdaten|login-?daten|credentials?";

    login(labels, r"[^\s/|]+", SLASH)
});

/// The same with a sign that's more often something else, so the password has to look like one.
static LOOSE_LOGIN: LazyLock<Regex> = LazyLock::new(|| {
    let labels = "logins?|log-in|zugang|zugangsdaten|login-?daten";

    login(
        labels,
        r"[^\s/|:,;]+",
        r"(?:[^\S\n]*[:,;][^\S\n]*|[^\S\n]+[-–][^\S\n]+)",
    )
});

/// These are more often about something else, such as a day and a time.
static ACCOUNT: LazyLock<Regex> = LazyLock::new(|| {
    let labels = "accounts?|anmeldung|anmeldedaten|konto|kundenkonto|user(?:name)?|benutzer(?:name)?|shop";

    login(labels, r"[^\s/|]+", SLASH)
});

/// An address is enough of a name, whatever stands before it.
static EMAIL: LazyLock<Regex> = LazyLock::new(|| {
    login(
        r"[\w-]{2,30}",
        r"[^\s/|:,;@<>()]+@[^\s/|:,;@<>()]+",
        r"[^\S\n]*[/|:][^\S\n]*",
    )
});

fn login(labels: &str, who: &str, between: &str) -> Regex {
    let pattern = format!(
        r"(?xi)
        \b(?<label>{labels})
        (?:[\ ]\([^)\n]{{0,40}}\))?
        [*_]*[^\S\n]*[:=][*_]*[^\S\n]*
        (?<who>{who})(?<between>{between})(?<value>[^\s/|]+?)[^\S\n]*(?:$|[\n,;()|]|\.(?:\s|$))"
    );

    Regex::new(&pattern).expect("the pattern is valid")
}

/// What stands behind an app or a place and has a number too: a version, a door, a time or a file.
static NAMED: LazyLock<Regex> = LazyLock::new(|| {
    let pattern = r"(?xi)^(?:
        (?:office|microsoft|windows|oauth|web|ipv|version|v|build|release|sprint|phase|level|team|tier|plan|q|kw
            |tor|gate|raum|room|zimmer|floor|etage|stock|halle|haus|platz|desk|parkplatz)[_-]?[0-9]+(?:\.[0-9]+)*
        | [0-9]{1,2}[:.][0-9]{2}(?:[ap]m)?
        | [\w-]+\.[a-z]{2,4}
    )$";

    Regex::new(pattern).expect("the pattern is valid")
});

/// What only the words that open a wallet are called.
const WALLET: &str = r"wallet|mnemonic|seed[\ -]?(?:phrase|words?)|(?:recovery|backup|secret)[\ -](?:phrase|seed)|wiederherstellungs(?:wörter|phrase|satz)";

static ABOUT_WALLETS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!("(?i){WALLET}")).expect("the pattern is valid"));

/// What the words that open a wallet come after. A seed can also be one for the garden.
static SEED: LazyLock<Regex> = LazyLock::new(|| {
    let pattern = format!(r"(?i)\b(?:{WALLET}|seed)\b[^\n:=]{{0,40}}(?:[:=]|\bis\b|\n)");

    Regex::new(&pattern).expect("the pattern is valid")
});

/// Right before the words, and with nothing else around them.
static ONLY_SEED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bseed\W{1,10}$").expect("the pattern is valid"));

/// How a site ends, besides with the two letters of a country.
const SITES: [&str; 36] = [
    "agency", "app", "aspx", "berlin", "biz", "blog", "box", "cloud", "com", "dev", "digital", "edu", "email", "gov",
    "group", "home", "htm", "html", "info", "intern", "internal", "intranet", "lan", "live", "local", "net", "online",
    "org", "page", "php", "shop", "site", "store", "studio", "tech", "xyz",
];

static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^\W_]+").expect("the pattern is valid"));

/// How many words open a wallet.
const SEEDS: [usize; 7] = [12, 15, 18, 20, 21, 24, 25];

/// How many of them have a checksum, the longest first.
const CHECKED: [usize; 5] = [24, 21, 18, 15, 12];
/// In a longer row, too many stretches would seem right by chance.
const MAX_ROW: usize = 30;

/// The list nearly all wallets take their words from (BIP-39), as it's published, with the place of each.
static WALLET_WORDS: LazyLock<HashMap<&str, usize>> = LazyLock::new(|| {
    let words = include_str!("wallet-words.txt").lines().enumerate();

    words.map(|(place, word)| (word, place)).collect()
});

/// Those on it that nearly every sentence has. A wallet hardly ever has more than a few.
const COMMON: [&str; 30] = [
    "about", "again", "all", "any", "can", "have", "into", "just", "like", "make", "more", "must", "only", "other",
    "that", "then", "there", "they", "this", "use", "very", "what", "when", "where", "will", "with", "you", "need",
    "one", "until",
];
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

/// Leave out whatever looks like a key or a password. Returns what each of them seems to be, or nothing if there
/// wasn't enough time to look for all of them.
pub fn leave_out(text: &mut String, until: Instant) -> Option<Vec<&'static str>> {
    // One text can be all there is in an import, so it isn't enough to look at the clock between them...
    let in_time = || Instant::now() <= until;
    let mut found: Vec<Found> = KEYS
        .find_iter(text)
        .take_while(|_| in_time())
        .map(|key| {
            let is_address = ["http", "webcal"].iter().any(|start| key.as_str().starts_with(start));

            (key.range(), if is_address { "a private address" } else { KEY })
        })
        .collect();

    for address in IN_ADDRESSES.captures_iter(text).take_while(|_| in_time()) {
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
            .take_while(|_| in_time())
            .filter_map(|bearer| bearer.name("value"))
            .filter(|value| is_mixed(value.as_str()))
            .map(|value| (value.range(), KEY)),
    );
    found.extend(said(text, until).0);

    for (logins, is_one) in [
        (&LOGIN, (|_, login| is_password(login)) as fn(&str, &Captures) -> bool),
        (&LOOSE_LOGIN, |_, login| {
            is_password(login) && is_strong(&login["value"])
        }),
        (&ACCOUNT, |text, login| is_password(login) && is_account(text, login)),
        (&EMAIL, |text, login| is_password(login) && is_account(text, login)),
    ] {
        found.extend(
            logins
                .captures_iter(text)
                .take_while(|_| in_time())
                .filter(|login| is_one(text, login))
                .filter_map(|login| Some((login.name("value")?.range(), PASSWORD))),
        );
    }

    found.extend(
        seeds(text, until)
            .0
            .into_iter()
            .map(|range| (range, "the words of a wallet")),
    );
    found.extend(
        LONG.find_iter(text)
            .take_while(|_| in_time())
            // Part of an address, such as the ID of a document...
            .filter(|long| !text[..long.start()].ends_with(['/', '.', '=', '#']))
            .filter(|long| is_random(long.as_str()))
            .map(|long| (long.range(), KEY)),
    );

    found.extend(
        CARD.find_iter(text)
            .take_while(|_| in_time())
            .filter(|card| is_card(card.as_str()))
            .map(|card| (card.range(), "a card number")),
    );
    found.extend(
        CLOUD
            .find_iter(text)
            .take_while(|_| in_time())
            .filter(|key| key.len() == 40 && is_jumbled(key.as_str()))
            .map(|key| (key.range(), KEY)),
    );

    if !in_time() {
        return None;
    }

    let found = joined(found);

    if found.is_empty() {
        return Some(Vec::new());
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

    Some(found.into_iter().map(|(_, kind)| kind).collect())
}

fn is_password(login: &Captures) -> bool {
    let (who, between, value) = (&login["who"], &login["between"], &login["value"]);
    // Two apps or places are no login, and neither is a page of a site...
    let has_sign = |char: char| char.is_ascii_digit() || "!@#$%^&*+=~?".contains(char);
    let is_page = between.trim().len() == between.len() && !who.contains('@') && is_site(who);

    value.len() >= 4 && value.contains(has_sign) && !is_page && !NAMED.is_match(value) && !is_placeholder(value)
}

/// Whether few other things look like it: letters with more than one number, or with a sign.
fn is_strong(value: &str) -> bool {
    let numbers = value.chars().filter(char::is_ascii_digit).count();

    is_mixed(value) && (numbers > 1 || value.contains(['!', '#', '$', '%', '^', '&', '*', '+', '~', '?']))
}

/// Whether it's a name and a password, and not a day, a place or a version. An address can have a user too.
fn is_account(text: &str, account: &Captures) -> bool {
    let (who, between, value) = (&account["who"], &account["between"], &account["value"]);
    let label = account["label"].to_lowercase();
    let is_address = account.get(0).is_some_and(|all| text[..all.start()].ends_with('/'));
    let is_apart = between.trim().len() < between.len();
    let has_email = who.contains('@');
    // Many write a name with a capital, but so are places and companies...
    let is_person = !who.contains(char::is_uppercase)
        || label != "shop" && who.chars().all(char::is_alphabetic) && is_strong(value);
    let is_user = ["user", "username", "benutzer", "benutzername"].contains(&label.as_str());
    let is_name = has_email || is_person && (is_apart || is_user && is_strong(value));
    let is_email = value.starts_with('@') || value.contains('@') && value.contains('.');
    let is_label = !has_email && value.contains('-') && value.chars().all(|char| char.is_alphanumeric() || char == '-');
    let is_setting = value
        .split_once('=')
        .is_some_and(|(name, value)| !value.is_empty() && name.chars().all(char::is_alphabetic));

    is_name && !is_address && value.chars().count() >= 6 && has_letters(value) && !(is_email || is_label || is_setting)
}

/// Whether a name is the address of a site.
fn is_site(name: &str) -> bool {
    let name = name.split(':').next().unwrap_or_default();

    name.rsplit_once('.').is_some_and(|(start, end)| {
        start.contains('.')
            || end.len() == 2 && end.chars().all(char::is_alphabetic)
            || SITES.contains(&end.to_lowercase().as_str())
    })
}

/// The words of wallets, and how many characters it went through to find them.
fn seeds(text: &str, until: Instant) -> (Vec<Range<usize>>, usize) {
    let mut found = listed_seeds(text, until);
    let mut read = text.len();
    let (mut at, mut looks) = (0, 0);

    // Some wallets have words of their own, so what a text says about them counts too...
    let mut labels = SEED.find_iter(text).peekable();

    while let Some(label) = labels.next().filter(|_| Instant::now() <= until) {
        // Some stand right behind another, but going back again and again would take long...
        looks = if label.end() < at { looks + 1 } else { 0 };

        // The last one is right before the words...
        if looks > 3 && labels.peek().is_some_and(|next| next.end() < at) {
            continue;
        }

        let (words, end) = seed(text, label.end());
        read += end - label.end();
        at = at.max(end);
        // Vegetables are no wallet. Wallets in other languages have accents...
        found.extend(words.filter(|words| ABOUT_WALLETS.is_match(label.as_str()) || !text[words.clone()].is_ascii()));
    }

    (found, read)
}

/// Words from the list that nearly all wallets use, one after another, whatever is between them.
fn listed_seeds(text: &str, until: Instant) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    // Where each word is, and its place on the list...
    let mut row: Vec<(Range<usize>, usize)> = Vec::new();

    for word in WORD.find_iter(text) {
        // They often have numbers in front, with or without a gap...
        let bare = word.as_str().trim_start_matches(|char: char| char.is_ascii_digit());

        // ...or behind "Word", and a page has its own marks between them.
        let is_number = |text: &str| text.trim_start().starts_with(|char: char| char.is_ascii_digit());
        let is_mark = text[..word.start()].ends_with(['<', '/']) && text[word.end()..].starts_with('>')
            || ["word", "wort"].contains(&bare.to_lowercase().as_str()) && is_number(&text[word.end()..]);

        if bare.is_empty() || is_mark {
            continue;
        }

        let listed = WALLET_WORDS.get(bare.to_lowercase().as_str()).copied();
        // What stands before a colon only says what follows...
        let is_label = row.last().is_some_and(|(last, _)| {
            text[last.end..]
                .strip_prefix(':')
                .is_some_and(|rest| rest.starts_with(char::is_whitespace))
        });

        if listed.is_none() || is_label {
            found.extend(wallets(text, &row));
            row.clear();

            if Instant::now() > until {
                return found;
            }
        }

        if let Some(place) = listed {
            row.push((word.end() - bare.len()..word.end(), place));
        }
    }

    found.extend(wallets(text, &row));

    found
}

/// The wallets among words in a row. Without a word about what they are, it takes the checksum that most have.
fn wallets(text: &str, row: &[(Range<usize>, usize)]) -> Vec<Range<usize>> {
    let (Some((first, _)), Some((last, _))) = (row.first(), row.last()) else {
        return Vec::new();
    };

    if row.len() < SEEDS[0] {
        return Vec::new();
    }

    let whole = first.start..last.end;
    let places: Vec<usize> = row.iter().map(|(_, place)| *place).collect();
    let kinds = places.iter().collect::<HashSet<_>>().len();
    // It can be there twice...
    let is_repeated = kinds >= SEEDS[0] && places.len().is_multiple_of(kinds);
    let near = text[..whole.start]
        .char_indices()
        .rev()
        .nth(200)
        .map_or(0, |(at, _)| at);
    let is_said = ABOUT_WALLETS.is_match(&text[near..whole.end]);
    // Some have the same words and another checksum...
    let is_seed = SEEDS.contains(&places.len())
        && !text[whole.clone()].contains(',')
        && ONLY_SEED.is_match(&text[near..whole.start]);

    if (is_said || is_seed || is_repeated && is_checked(&places[..kinds])) && (is_repeated || is_varied(&places)) {
        return vec![whole];
    }

    if row.len() > MAX_ROW {
        return Vec::new();
    }

    // Words around it can be on the list as well, so all that fit are taken...
    CHECKED
        .iter()
        .flat_map(|count| row.windows(*count).zip(places.windows(*count)))
        .filter(|(_, places)| is_varied(places) && is_checked(places))
        .map(|(words, _)| words[0].0.start..words[words.len() - 1].0.end)
        .collect()
}

/// Whether they're not a sentence, which has more common words, or a list that repeats its own.
fn is_varied(places: &[usize]) -> bool {
    let kinds: HashSet<usize> = places.iter().copied().collect();
    let common = COMMON
        .iter()
        .filter(|word| WALLET_WORDS.get(*word).is_some_and(|place| kinds.contains(place)))
        .count();

    kinds.len() * 4 >= places.len() * 3 && common * 4 <= places.len()
}

/// Whether the last bits of the words are the checksum of all others, as BIP-39 has it.
fn is_checked(places: &[usize]) -> bool {
    if !CHECKED.contains(&places.len()) {
        return false;
    }

    let bits: Vec<u8> = places
        .iter()
        .flat_map(|place| (0..11).rev().map(move |bit| (place >> bit & 1) as u8))
        .collect();
    let (random, sum) = bits.split_at(places.len() / 3 * 32);
    let bytes: Vec<u8> = random
        .chunks(8)
        .map(|bits| bits.iter().fold(0, |byte, bit| byte << 1 | bit))
        .collect();
    let first = Sha256::digest(bytes)[0];

    sum.iter().enumerate().all(|(at, bit)| first >> (7 - at) & 1 == *bit)
}

/// The words of a wallet that start at one place, up to the end of a line, and where it stopped looking.
fn seed(text: &str, start: usize) -> (Option<Range<usize>>, usize) {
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

            // An accent can be a character of its own...
            let is_letter = |char: char| char.is_alphabetic() || ('\u{300}'..='\u{36f}').contains(&char);
            let letters = bare.chars().filter(|char| char.is_alphabetic()).count();
            let is_one = (3..=8).contains(&letters) && bare.chars().all(is_letter);

            if !is_one || NEVER_SEEDS.contains(&bare.to_lowercase().as_str()) {
                return (first.zip(end).map(|(first, end)| first..end), at);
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

    (first.zip(end).map(|(first, end)| first..end), at)
}

fn is_line_end(text: &str) -> bool {
    let rest = text.trim_start_matches([' ', '\t', '.', '\r']);

    rest.is_empty() || rest.starts_with('\n')
}

/// What a text says a password, a key or something like that is, and how many characters it went through to
/// find out.
fn said(text: &str, until: Instant) -> (Vec<Found>, usize) {
    let mut found = Vec::new();
    let mut read = 0;
    let mut at = 0;

    while let Some(one) = SAID.captures_at(text, at).filter(|_| Instant::now() <= until) {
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
        leave_out(&mut text, later());

        text
    }

    fn later() -> Instant {
        Instant::now() + std::time::Duration::from_secs(3_600)
    }

    /// Words nobody uses, with the right checksum.
    fn wallet(count: usize, made_from: u8) -> Vec<&'static str> {
        let words: Vec<&str> = include_str!("wallet-words.txt").lines().collect();
        let mut places: Vec<usize> = (0..count)
            .map(|at| (at * 677 + usize::from(made_from) * 131 + 90) % 2_048)
            .collect();
        let last = (0..2_048).find(|last| {
            places[count - 1] = *last;

            is_checked(&places)
        });
        places[count - 1] = last.expect("a checksum");

        places.into_iter().map(|place| words[place]).collect()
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
                "My recovery [left out]",
            ),
            (
                "Wallet seed:\narmy\nvan\ndefense\ncarry\njealous\ntrue\ngarbage\nclaim\necho\nmedia\nmake\ncrunch\n\nBe brief",
                "Wallet seed:\n[left out]\n\nBe brief",
            ),
            ("session_id=a1b2c3d4e5", "session_id=[left out]"),
            ("Account: anna / Sommer2024!", "Account: anna / [left out]"),
            (
                "Account: anna@example.com / hunter2",
                "Account: anna@example.com / [left out]",
            ),
            ("Anmeldung: anna / Sommer2024", "Anmeldung: anna / [left out]"),
            ("Login: anna.berg/Sommer2024", "Login: anna.berg/[left out]"),
            ("Login: anna / 2004", "Login: anna / [left out]"),
            (
                "**Login:** anna / hunter2 (at home)",
                "**Login:** anna / [left out] (at home)",
            ),
            ("Login (shop): anna / hunter2", "Login (shop): anna / [left out]"),
            ("Username: anna / hunter2", "Username: anna / [left out]"),
            ("User: Login:anna/Hunter22", "User: Login:anna/[left out]"),
            ("Konto: Anna / Sommer2024!", "Konto: Anna / [left out]"),
            ("Benutzer: Max / geheim123", "Benutzer: Max / [left out]"),
            ("User: admin/hunter22", "User: admin/[left out]"),
            (
                "Konto: anna@firma.example / Winter-2024",
                "Konto: anna@firma.example / [left out]",
            ),
            ("Login: anna:Sommer2024!", "Login: anna:[left out]"),
            ("Login: anna, Sommer2024!", "Login: anna, [left out]"),
            ("Login: anna - Sommer2024.", "Login: anna - [left out]."),
            (
                "E-Mail: anna@firma.example / Winter2024",
                "E-Mail: anna@firma.example / [left out]",
            ),
            (
                "Films: anna@firma.example:Winter2024",
                "Films: anna@firma.example:[left out]",
            ),
            ("Shop: anna / geheim123", "Shop: anna / [left out]"),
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
            "Login: github.io/start2024",
            "Login: portal.firma.local/start1",
            "Login: example.io:8080/start24",
            "Account: Berlin / 2024",
            "Anmeldung: Montag/18:30",
            "Anmeldung: mo / 18:00",
            "Anmeldung: Mail / info@example.com",
            "Accounts: 4400 / 4410",
            "Account: prod / us-east-1",
            "User: admin / role=editor",
            "| Account: sales | Q4-2024 |",
            "Account: node / v18.2",
            "mysql://username:$DB_PASS@localhost/app123",
            "Login: router.lan/admin1",
            "Topics: travel, food, music, sport, art, science, health, camera, video, photo, garden, kitchen",
            "Animals: cat, dog, bird, lion, tiger, fox, wolf, monkey, zebra, snake, turtle, whale, spider",
            "Accounts: Google / Office365",
            "Account: Acme / ACME-1234",
            "Account: marketing/team1",
            "Backup: copy every photo from her phone onto that drive each Sunday night before bed.",
            "Backup: immer erst jede Datei sichern und dann das alte Backup vom Server nehmen.",
            "Seed: tomato, basil, onion, carrot, pepper, bean, corn, squash, radish, lettuce, spinach, kale, leek (early)",
            "When you can, use this one only until they have more, then make another like that",
            "Login: GitHub / GitLab",
            "Login: GitHub / Office365",
            "Login: SSO / OAuth2",
            "Login: Monday, Room12",
            "Zugang: Haupteingang / Tor12",
            "Zugang: Montag / 18:30",
            "Account: billing / invoice2024.pdf",
            "user: anna / version2",
            "E-Mail: anna@firma.example / max2@firma.example",
            "Backup topics: travel, food, music, sport, art, science, health, camera, video, photo, garden, kitchen",
            "Recovery week menu: banana, orange, apple, bread, rice, chicken, egg, fish, milk, olive, onion, sugar",
            "Seed: tomato basil onion carrot pepper bean corn squash radish lettuce spinach kale",
            "Ledger categories: rent, food, travel, music, sport, gift, tax, office, phone, school, health, garden",
            "Backup is made every night from both office servers onto that small black disk",
            "apple ball cat dog egg fish girl hat ice jacket kite lion",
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

    #[test]
    fn leaves_out_the_words_of_a_wallet_however_they_are_written() {
        assert_eq!(WALLET_WORDS.len(), 2_048);

        let words = "army van defense carry jealous true garbage claim echo media make crunch gospel lava tide \
                     ugly loud wolf pave okay sugar tent visa west";
        let words: Vec<&str> = words.split(' ').collect();

        for count in [12, 15, 18, 20, 21, 24] {
            for between in [
                " ",
                ", ",
                ". ",
                "\n",
                ".\n",
                "\n\n",
                " - ",
                " / ",
                "; ",
                "** **",
                "` `",
                "\n- [ ] ",
                "\n001 ",
                "\n1. 1. ",
                " | 7 | ",
                ":",
                "<br>",
                "</li><li>",
                "\nWord 3: ",
                "\nWort 3: ",
                "\n3/24 ",
                ",\n(4) ",
            ] {
                for (before, after) in [
                    ("Seed phrase: ", ". Never share it."),
                    ("Seedphrase\n2023\n", " (don't lose it)"),
                    ("Wiederherstellungswörter: \"", "\""),
                    ("**Wallet:** 24 words: **1. ", "** and never share it"),
                    ("My wallet ", ", keep it at home"),
                ] {
                    let left = without(&format!("{before}{}{after}", words[..count].join(between)));

                    // Some of what's around them may be on the list too...
                    assert!(left.contains("[left out]"), "{between:?}: {left}");
                    assert!(
                        words[..count].iter().all(|word| !left.contains(word)),
                        "{between:?}: {left}"
                    );
                }
            }
        }

        // Not on that list, so only what stands before them tells.
        let others = "alfa bravo delta golf hotel india kilo lima oscar papa romeo sierra tango uniform victor \
                      whiskey xray yankee zulu oxen";
        assert_eq!(without(&format!("Seed phrase: {others}")), "Seed phrase: [left out]");
        assert_eq!(
            without(&format!("Wallet\nSeed phrase\n{others}")),
            "Wallet\nSeed phrase\n[left out]"
        );
        let chained = without(&format!("Wallet\nSeed\nRecovery phrase\nBackup\nMnemonic\n{others}"));
        assert!(others.split(' ').all(|word| !chained.contains(word)), "{chained}");
        assert_eq!(without(others), others);

        // Without a word about what it is, and twice...
        let one = words[..12].join(" ");
        assert_eq!(without(&one), "[left out]");
        assert_eq!(without(&format!("{one}\n{one}")), "[left out]");
    }

    /// The checksum tells, whatever stands around the words.
    #[test]
    fn leaves_out_a_wallet_nobody_says_is_one() {
        for count in CHECKED {
            for made_from in 0..20 {
                let words = wallet(count, made_from);

                for between in [" ", ", ", "\", \"", "\n"] {
                    for (before, after) in [
                        ("Keep ", ""),
                        ("Never share this: ", " again"),
                        ("Save this ", " for me"),
                        ("", ". This is mine."),
                        ("Metamask: ", ""),
                        ("My 12 words: ", ""),
                        ("Secret words: ", ""),
                        ("[\"", "\"]"),
                        ("", " (my backup)"),
                        ("Ledger: ", ""),
                    ] {
                        let left = without(&format!("{before}{}{after}", words.join(between)));
                        let kept = words
                            .iter()
                            .filter(|word| !before.contains(**word) && !after.contains(**word))
                            .filter(|word| left.contains(*word))
                            .count();

                        assert!(
                            left.contains("[left out]") && kept == 0,
                            "{before:?} {between:?}: {left}"
                        );
                    }
                }
            }
        }

        // An example that BIP-39 itself gives, and the same with a wrong last word...
        let example = "legal winner thank year wave sausage worth useful legal winner thank";
        assert_eq!(without(&format!("Keep {example} yellow")), "Keep [left out]");
        assert_eq!(without(&format!("Keep {example} year")), format!("Keep {example} year"));

        // One of another kind has no such checksum...
        let mut words = wallet(12, 1);
        words.swap(0, 1);
        let words = words.join(" ");
        assert_eq!(without(&format!("Seed: {words}")), "Seed: [left out]");

        let spanish = "ábaco balcón cráter dátil éxito fábula lápiz música océano página ratón túnel";
        assert_eq!(without(&format!("Seed: {spanish}")), "Seed: [left out]");
        let apart = spanish.replace('á', "a\u{301}");
        assert_eq!(without(&format!("Seed: {apart}")), "Seed: [left out]");
    }

    /// One text can be all of an import, and everyone else waits for it.
    #[test]
    fn stops_when_the_time_is_up() {
        let mut text = "password for ".repeat(1_000);

        assert_eq!(leave_out(&mut text, Instant::now()), None);
        assert_eq!(said(&text, Instant::now()).1, 0);
        assert!(listed_seeds(&format!("{} no. ", wallet(12, 1).join(" ")).repeat(9), Instant::now()).len() < 2);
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
            "seed\n",
            "seed seed\n",
            "seed:",
            "seed, ",
        ] {
            let mut text = part.repeat(50_000 / part.len());
            let (_, read) = said(&text, later());

            // The rest of a line is looked at too, up to 200 characters for each...
            assert!(read <= text.len() * 50, "{part:?}: {read}");
            assert!(seeds(&text, later()).1 <= text.len() * 6, "{part:?}");
            leave_out(&mut text, later());
        }
    }

    #[test]
    fn counts_each_once() {
        let mut text = format!("token: {} and password: abc", key("ghp_"));

        assert_eq!(leave_out(&mut text, later()), Some(vec![KEY, PASSWORD]));
        assert_eq!(text, "token: [left out] and password: [left out]");
    }
}
