use std::sync::LazyLock;

use regex::{Captures, Regex};
use serde_json::Value;

/// The same rules as `resources/js/lib/reveal.ts`, so what goes to the owner unchecked is what the
/// page spells out for them. `tests/fixtures/hidden-characters.json` holds both to the same answers.
///
/// Emoji, and scripts that join letters, need some invisible characters. Those are fine where they
/// belong, after something that can be seen, and nowhere else.
static PATTERN: LazyLock<Regex> = LazyLock::new(|| {
    let pattern = r"(?x)
        \p{Extended_Pictographic}[\u{FE0F}\p{Emoji_Modifier}]?
            (?:\u{200D}\p{Extended_Pictographic}[\u{FE0F}\p{Emoji_Modifier}]?)+
        | \p{Emoji}[\u{FE0E}\u{FE0F}]\u{20E3}?
        | \u{1F3F4}\u{E0067}\u{E0062}
            (?:\u{E0065}\u{E006E}\u{E0067}|\u{E0073}\u{E0063}\u{E0074}|\u{E0077}\u{E006C}\u{E0073})\u{E007F}
        | (?<joined>
            [[\p{scx=Arab}\p{scx=Syrc}\p{scx=Mong}\p{scx=Deva}\p{scx=Bengali}\p{scx=Guru}\p{scx=Gujr}\p{scx=Orya}
             \p{scx=Taml}\p{scx=Telu}\p{scx=Knda}\p{scx=Mlym}\p{scx=Sinh}\p{scx=Mymr}\p{scx=Khmr}]
             --\p{Default_Ignorable_Code_Point}]
            [\u{200C}\u{200D}])
        | (?<varied>
            [\p{Script=Mongolian}--\p{Default_Ignorable_Code_Point}][\u{180B}-\u{180D}\u{180F}]
            | \p{Script=Han}[\u{E0100}-\u{E01EF}])
        | (?<hidden>
            [\p{Cc}--[\t\n]]
            | [[\p{Default_Ignorable_Code_Point}\p{Cf}]
                --[\u{0600}-\u{0605}\u{06DD}\u{070F}\u{0890}\u{0891}\u{08E2}\u{110BD}\u{110CD}]]
            | [\u{2028}\u{2029}\u{2800}])";

    Regex::new(pattern).expect("the pattern is valid")
});

static FORMAT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\p{Cf}").expect("the pattern is valid"));

static IGNORABLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\p{Default_Ignorable_Code_Point}").expect("the pattern is valid"));

/// Whether a text has characters a model reads and a person can't see, or that change the order of
/// what they see.
pub fn has_hidden(text: &str) -> bool {
    PATTERN.captures_iter(text).any(|found| {
        found.name("hidden").is_some()
            // One of these is fine after a letter. A row of them could spell something out...
            || is_followed(&found, "joined", text, &FORMAT)
            || is_followed(&found, "varied", text, &IGNORABLE)
    })
}

/// Spell out what `has_hidden` finds, as the page does.
pub fn reveal(text: &str) -> String {
    replace(text, |char| format!("⟨U+{:04X}⟩", u32::from(char)))
}

/// Leave out what `has_hidden` finds.
pub fn strip(text: &str) -> String {
    let mut text = replace(text, |_| String::new());

    // What was between two of them may have kept the second one in its place...
    for _ in 0..10 {
        if !has_hidden(&text) {
            break;
        }

        text = replace(&text, |_| String::new());
    }

    text
}

fn replace(text: &str, by: impl Fn(char) -> String) -> String {
    let mut shown = String::with_capacity(text.len());
    let mut last = 0;

    for found in PATTERN.captures_iter(text) {
        let hidden = found.name("hidden").map(|part| part.range()).or_else(|| {
            let is_out_of_place =
                is_followed(&found, "joined", text, &FORMAT) || is_followed(&found, "varied", text, &IGNORABLE);
            let whole = found.get_match();

            // The letter before it can be seen, so only the last character counts...
            is_out_of_place.then(|| {
                let start = whole.as_str().char_indices().next_back().map_or(0, |(at, _)| at);
                whole.start() + start..whole.end()
            })
        });

        if let Some(hidden) = hidden {
            shown.push_str(&text[last..hidden.start]);
            shown.extend(text[hidden.clone()].chars().map(&by));
            last = hidden.end;
        }
    }

    shown + &text[last..]
}

fn is_followed(found: &Captures, name: &str, text: &str, by: &Regex) -> bool {
    found.name(name).is_some_and(|part| by.is_match(&text[part.end()..]))
}

/// The same, for every name and text in a tool's arguments.
pub fn has_hidden_in(value: &Value) -> bool {
    match value {
        Value::String(text) => has_hidden(text),
        Value::Array(items) => items.iter().any(has_hidden_in),
        Value::Object(fields) => fields
            .iter()
            .any(|(name, value)| has_hidden(name) || has_hidden_in(value)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn agrees_with_the_page_about_what_is_hidden() {
        let cases: Vec<(String, String)> =
            serde_json::from_str(include_str!("../../tests/fixtures/hidden-characters.json")).expect("valid cases");

        for (text, revealed) in cases {
            assert_eq!(has_hidden(&text), text != revealed, "{revealed}");
            assert_eq!(reveal(&text), revealed);
            assert!(!has_hidden(&strip(&text)), "{revealed}");
        }
    }

    #[test]
    fn looks_everywhere_in_the_arguments() {
        for arguments in [json!({ "a": ["ls\r"] }), json!({ "a\u{200b}": 1 })] {
            assert!(has_hidden_in(&arguments));
        }

        assert!(!has_hidden_in(&json!({ "a": ["ls\n", 1, null] })));
    }
}
