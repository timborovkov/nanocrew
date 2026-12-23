/// Who a message in a group is for.
#[derive(Debug, PartialEq, Eq)]
pub enum Addressed {
    Named(Vec<u64>),
    Everyone,
    /// It names nobody.
    Open,
}

/// Read the mentions in a message.
///
/// `picked` holds the IDs of nanos chosen from the list, because two can have the same name.
pub fn read(text: &str, picked: &[u64], members: &[(u64, String)]) -> Addressed {
    let mut named = Vec::new();
    let mut everyone = false;
    let mut before = None;

    for (at, character) in text.char_indices() {
        // An `@` inside a word is an email address...
        let starts = character == '@' && !before.is_some_and(char::is_alphanumeric);
        before = Some(character);

        if !starts {
            continue;
        }

        let rest = &text[at + 1..];
        let longest = members
            .iter()
            .filter(|(_, name)| names(rest, name))
            .map(|(_, name)| name.chars().count())
            .max();

        // A nano called "All" is that nano, not everyone...
        let Some(longest) = longest else {
            everyone |= names(rest, "everyone") || names(rest, "all");
            continue;
        };

        let matches: Vec<u64> = members
            .iter()
            .filter(|(_, name)| name.chars().count() == longest && names(rest, name))
            .map(|(id, _)| *id)
            .collect();
        let chosen: Vec<u64> = matches.iter().copied().filter(|id| picked.contains(id)).collect();

        named.extend(if chosen.is_empty() { matches } else { chosen });
    }

    if everyone {
        return Addressed::Everyone;
    }

    if named.is_empty() {
        return Addressed::Open;
    }

    named.sort_unstable();
    named.dedup();

    Addressed::Named(named)
}

/// The text after the mentions it starts with. The page reads it the same way, in `lib/mentions.ts`.
pub fn after<'a>(text: &'a str, members: &[(u64, String)]) -> &'a str {
    let mut rest = text;

    while let Some(mention) = rest.trim_start().strip_prefix('@') {
        let known = members.iter().map(|(_, name)| name.as_str()).chain(["everyone", "all"]);
        let Some(longest) = known
            .filter(|name| names(mention, name))
            .map(|name| name.chars().count())
            .max()
        else {
            break;
        };
        let end = mention.char_indices().nth(longest).map_or(mention.len(), |(at, _)| at);

        rest = mention[end..].trim_start_matches(|c: char| c.is_whitespace() || c == ',' || c == ':');
    }

    rest
}

/// Whether the text starts with this whole name, in any case.
fn names(text: &str, name: &str) -> bool {
    let mut rest = text.chars();

    let same = name.chars().all(|expected| {
        rest.next()
            .is_some_and(|found| found.to_lowercase().eq(expected.to_lowercase()))
    });

    same && !name.is_empty() && !rest.next().is_some_and(char::is_alphanumeric)
}

/// Whether a nano ended its message with a question, so the owner's next words are the answer.
pub fn asks(text: &str) -> bool {
    text.trim_end_matches(|character: char| character.is_whitespace() || "*_`\"')”’".contains(character))
        .ends_with(['?', '？'])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(serde::Deserialize)]
    struct Case {
        name: String,
        text: String,
        picked: Vec<u64>,
        members: Vec<(u64, String)>,
        to: serde_json::Value,
    }

    /// The page says who a message is for before it's sent, so its test reads the same file.
    #[test]
    fn a_message_goes_to_whom_it_names() {
        let cases: Vec<Case> =
            serde_json::from_str(include_str!("../../tests/mentions.json")).expect("the shared cases");

        for case in cases {
            let to = match read(&case.text, &case.picked, &case.members) {
                Addressed::Named(ids) => serde_json::json!(ids),
                Addressed::Everyone => serde_json::json!("everyone"),
                Addressed::Open => serde_json::Value::Null,
            };

            assert_eq!(to, case.to, "{}", case.name);
        }
    }

    #[test]
    fn the_rest_comes_after_the_names() {
        let members = [(1, "Pip".to_owned()), (2, "Pip Two".to_owned())];

        for (text, rest) in [
            ("@Pip /report", "/report"),
            ("@pip two, @Everyone: /report May", "/report May"),
            ("/report @Pip", "/report @Pip"),
            (" /report", " /report"),
            ("@Rex /report", "@Rex /report"),
            ("@Pipa /report", "@Pipa /report"),
            ("@Pip", ""),
        ] {
            assert_eq!(after(text, &members), rest, "{text}");
        }
    }

    #[test]
    fn a_question_is_noticed_through_markdown() {
        assert!(asks("Which **one?**\n"));
        assert!(!asks("Why? Because."));
    }
}
