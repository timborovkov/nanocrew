//! Keeps the numbers of payment cards out of everything a browser says. A site can show one again long after
//! it was typed.

use std::sync::PoisonError;

use serde_json::Value;

use super::Sandbox;
use super::browser::Page;

pub const HIDDEN_CARD: &str = "[card number hidden]";
/// How many characters some put between two digits, such as a space or a dash.
const BETWEEN: usize = 3;

impl Sandbox {
    /// Take these numbers out of all that a computer's browser says from now on.
    pub fn hide_numbers(&self, name: &str, numbers: Vec<String>) {
        if numbers.is_empty() {
            return;
        }

        let mut hidden = self.hidden.lock().unwrap_or_else(PoisonError::into_inner);
        let known = hidden.entry(name.to_owned()).or_default();

        for number in numbers {
            if !known.contains(&number) {
                known.push(number);
            }
        }
    }

    pub(super) fn hidden_numbers(&self, name: &str) -> Vec<String> {
        let hidden = self.hidden.lock().unwrap_or_else(PoisonError::into_inner);

        hidden.get(name).cloned().unwrap_or_default()
    }
}

/// Every text in there without the numbers.
pub(super) fn hide_in(value: &mut Value, numbers: &[String]) {
    match value {
        Value::String(text) => hide(text, numbers),
        Value::Array(items) => items.iter_mut().for_each(|item| hide_in(item, numbers)),
        Value::Object(fields) => {
            let is_named = fields.keys().any(|name| {
                let mut name = name.clone();
                hide(&mut name, numbers);
                name.contains(HIDDEN_CARD)
            });

            if is_named {
                *fields = std::mem::take(fields)
                    .into_iter()
                    .map(|(mut name, value)| {
                        hide(&mut name, numbers);
                        (name, value)
                    })
                    .collect();
            }

            fields.values_mut().for_each(|item| hide_in(item, numbers));
        }
        // JavaScript keeps one as a number just as well...
        Value::Number(number) => {
            let mut text = number.to_string();
            hide(&mut text, numbers);

            if text.contains(HIDDEN_CARD) {
                *value = Value::String(text);
            }
        }
        Value::Null | Value::Bool(_) => {}
    }
}

pub(super) fn hide_on(page: &mut Page, numbers: &[String]) {
    for text in [&mut page.address, &mut page.title, &mut page.controls, &mut page.text] {
        hide(text, numbers);
    }

    page.dismissed.iter_mut().for_each(|text| hide(text, numbers));

    for tab in &mut page.other_tabs {
        hide(&mut tab.address, numbers);
        hide(&mut tab.title, numbers);
    }
}

pub(super) fn shows(page: &Page) -> bool {
    [&page.address, &page.title, &page.controls, &page.text]
        .iter()
        .any(|text| text.contains(HIDDEN_CARD))
}

pub(super) fn hide(text: &mut String, numbers: &[String]) {
    for number in numbers.iter().filter(|number| !number.is_empty()) {
        let mut without = String::new();
        let mut from = 0;
        let mut at = 0;

        while at < text.len() {
            if let Some(length) = reads(&text[at..], number) {
                without.push_str(&text[from..at]);
                without.push_str(HIDDEN_CARD);
                at += length;
                from = at;
            } else {
                at += text[at..].chars().next().map_or(1, char::len_utf8);
            }
        }

        if from > 0 {
            without.push_str(&text[from..]);
            *text = without;
        }
    }
}

/// How many bytes of this the number takes, if it starts right here.
fn reads(text: &str, number: &str) -> Option<usize> {
    let mut rest = text;

    for (at, digit) in number.chars().enumerate() {
        if at > 0 {
            for _ in 0..BETWEEN {
                match separator(rest) {
                    Some(length) => rest = &rest[length..],
                    None => break,
                }
            }
        }

        rest = rest.strip_prefix(digit)?;
    }

    Some(text.len() - rest.len())
}

/// A character that isn't a letter or a digit, also the way an address has it.
fn separator(text: &str) -> Option<usize> {
    let first = text.chars().next()?;

    if first == '%' {
        let code = text.get(1..3)?;
        let byte = u8::from_str_radix(code, 16).ok()?;

        return (!byte.is_ascii_alphanumeric()).then_some(3);
    }

    (!first.is_alphanumeric()).then(|| first.len_utf8())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_number_is_hidden_however_it_is_written() {
        let numbers = ["4242424242424242".to_owned()];

        for text in [
            "4242424242424242",
            "4242 4242 4242 4242",
            "4242-4242-4242-4242",
            "4242 - 4242 - 4242 - 4242",
            "4242\n4242\n4242\n4242",
            "4242\u{a0}4242\u{a0}4242\u{a0}4242",
            "4242%204242%204242%204242",
            "4242+4242+4242+4242",
            "4242%C2%A04242%C2%A04242%C2%A04242",
        ] {
            let mut said = format!("Card: {text}, thanks é");
            hide(&mut said, &numbers);

            assert_eq!(said, format!("Card: {HIDDEN_CARD}, thanks é"));
        }

        for text in ["•••• 4242", "4242 4242", "4242 4242 4242 4243", "Order 42424"] {
            let mut said = text.to_owned();
            hide(&mut said, &numbers);

            assert_eq!(said, text);
        }
    }

    #[test]
    fn it_is_hidden_wherever_it_is_in_an_answer() {
        let mut answer = json!({
            "list": ["4242 4242 4242 4242", { "4242424242424242": 4_242_424_242_424_242_u64 }],
            "fine": [1, null, true, "4242"],
        });
        hide_in(&mut answer, &["4242424242424242".to_owned()]);

        assert_eq!(
            answer,
            json!({ "list": [HIDDEN_CARD, { HIDDEN_CARD: HIDDEN_CARD }], "fine": [1, null, true, "4242"] })
        );
    }
}
