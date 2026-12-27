//! Types a login its owner keeps here. The nano says which fields it goes in, and never gets to see what
//! was typed: not in an answer, in an error or on the page afterwards.

use std::time::Duration;

use laravel::http::client::reqwest::Url;
use serde_json::{Value, json};

use super::browser::{BEGAN, MOVED, Page, moved, or_moved, parse_address, stay_on};
use super::docker::unavailable;
use super::{Mode, Sandbox, ScreenOf};

/// Checks where it is, looks at the field and types, all in one go, so the page can't change in between. The
/// field is the one that has the keyboard.
const TYPE: &str = include_str!("type_secret.js");
/// Waits until the page took the password, and empties the field if it's still there then. Or a nano could have
/// the page show it.
pub(super) const CLEAR: &str = include_str!("clear_secrets.js");
const PATIENCE: Duration = Duration::from_secs(8);
const HIDDEN: &str = "[hidden]";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Secret {
    Username,
    Password,
    Code,
}

/// A field on the page, and what of the login goes in it. It has no `Debug`, so nothing logs it.
pub struct SecretFilling<'a> {
    pub reference: &'a str,
    pub label: &'a str,
    pub kind: Secret,
    pub value: &'a str,
}

impl Secret {
    fn word(self) -> &'static str {
        match self {
            Self::Username => "username",
            Self::Password => "password",
            Self::Code => "code",
        }
    }
}

impl Sandbox {
    /// Type a login on its own site, send it with a button or Enter, and read the page.
    ///
    /// All of it is one script on the computer, so if the nano is stopped meanwhile, the password still
    /// doesn't stay on the page.
    pub async fn sign_in(
        &self,
        name: &str,
        site: &str,
        fields: &[SecretFilling<'_>],
        button: Option<(&str, &str)>,
    ) -> laravel::Result<Page> {
        let origin = parse_address(site)?.origin().ascii_serialization();
        let passwords: Vec<_> = fields
            .iter()
            .filter(|field| field.kind == Secret::Password)
            .map(|field| field.value)
            .collect();

        if !self.keeps_browser_apart(name).await? {
            return Err(laravel::abort_with(
                422,
                "This computer has an older image, where commands can read what's typed in the browser. So nothing was \
                 typed. Ask your owner to sign in themselves, with request_takeover.",
            ));
        }

        // Some sites show a password or code as it's typed...
        self.end_recording(name, ScreenOf::Browser).await?;

        if let Mode::Fake(fake) = &*self.here()? {
            if !fake.page().address.starts_with(&origin) {
                return Err(moved(&origin));
            }

            for field in fields {
                fake.note_secret(field.kind, field.value);
            }

            return Ok(without(fake.page(), &passwords));
        }

        let began = self
            .act(name, &[json!(["eval", stay_on(&origin)]), json!(["eval", BEGAN])])
            .await
            .map_err(|error| or_moved(error, &origin))?;
        let began = began[1].value().cloned().unwrap_or_default();
        let guard = json!([
            "eval",
            format!(
                "{}; if ({BEGAN} !== {began}) throw new Error({})",
                stay_on(&origin),
                json!(MOVED)
            )
        ]);
        let controls = self.controls(name).await?;
        let mut steps = Vec::new();

        for field in fields {
            controls.role(field.reference, field.label)?;
            steps.push(json!(["focus", at(field.reference)]));
            steps.push(json!(["eval", type_in(&origin, &began, field)]));
        }

        if let Some((reference, label)) = button {
            controls.role(reference, label)?;
        }

        let typed = steps.len();
        steps.push(guard);
        steps.push(match button {
            Some((reference, _)) => json!(["click", at(reference)]),
            None => json!(["press", "Enter"]),
        });

        let patience = u64::try_from(PATIENCE.as_millis())?;
        let clear = json!([["eval", call(CLEAR, &json!(patience))]]).to_string();
        // Its answer isn't needed: it only fails if the page is gone, and the password with it...
        let after = format!("agent-browser batch --json <<'NANOCREW' >/dev/null 2>&1 8>&-\n{clear}\nNANOCREW");
        let answers = self.browse_and(name, &steps, &["--bail"], &after).await?;

        if let Some(at) = answers.iter().position(|answer| !answer.success) {
            let error = answers[at].error();

            // Some pages go on by themselves once a code is complete, and take the button with them...
            if at < typed {
                return Err(why_not(error, &origin));
            }
        } else if answers.len() < steps.len() {
            return Err(unavailable("the browser gave half an answer"));
        }

        Ok(without(self.read_page(name).await?, &passwords))
    }
}

pub(super) fn at(reference: &str) -> String {
    format!("@{}", reference.trim_start_matches('@'))
}

fn type_in(origin: &str, began: &Value, field: &SecretFilling<'_>) -> String {
    let given = json!({
        "origin": origin,
        "began": began,
        "moved": MOVED,
        "kind": field.kind.word(),
        "text": field.value,
    });

    call(TYPE, &given)
}

/// Have one of the scripts run with this.
pub(super) fn call(script: &str, given: &Value) -> String {
    let (_, function) = script.split_once('\n').expect("a comment on top");

    format!("({})({given})", function.trim_end().trim_end_matches(';'))
}

/// In our own words only, because the browser's could repeat what was typed.
fn why_not(error: &str, origin: &str) -> laravel::Error {
    let reason = match error {
        _ if error.contains(MOVED) => return moved(origin),
        _ if error.contains("nanocrew: another field") => {
            "One of these isn't the right kind of field, so nothing was sent. A password only goes in a field that hides \
             it, so if the page shows what's typed, have it hide that first. Read the page again."
        }
        _ if error.contains("nanocrew: locked") => {
            "One of these fields can't be typed in now, so nothing was sent. Read the page again."
        }
        _ if error.contains("nanocrew: elsewhere") => {
            "This form sends what's typed to another site than the login is for, so nothing was sent. If it's the right \
             page, ask your owner to sign in themselves, with request_takeover."
        }
        _ if error.contains("nanocrew: too short") => {
            "One of these fields doesn't take all of it, so nothing was sent. Read the page again."
        }
        _ => "The browser couldn't type in one of these fields, so nothing was sent. Read the page again.",
    };

    laravel::abort_with(422, reason)
}

/// The page without the passwords, should it repeat one.
fn without(mut page: Page, passwords: &[&str]) -> Page {
    let hide = |text: &mut String| {
        for spelling in passwords.iter().flat_map(|password| spellings(password)) {
            if text.contains(&spelling) {
                *text = text.replace(&spelling, HIDDEN);
            }
        }
    };

    hide(&mut page.address);
    hide(&mut page.title);
    hide(&mut page.controls);
    hide(&mut page.text);
    page.dismissed.iter_mut().for_each(hide);

    for tab in &mut page.other_tabs {
        hide(&mut tab.address);
        hide(&mut tab.title);
    }

    page
}

/// A password as it is, and as an address would have it.
fn spellings(password: &str) -> Vec<String> {
    let mut address = Url::parse("https://example.com").expect("an address");
    address.query_pairs_mut().append_key_only(password);
    let in_query = address.query().unwrap_or_default().to_owned();

    let mut all = vec![password.to_owned(), in_query.replace('+', "%20"), in_query];
    all.retain(|spelling| !spelling.is_empty());

    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_never_repeats_the_password() {
        let secret = "s3cret & \"co\"";
        let page = Page {
            address: "https://example.com/?p=s3cret+%26+%22co%22&q=s3cret%20%26%20%22co%22".to_owned(),
            title: "Hi".to_owned(),
            controls: format!("- textbox \"Password\" [ref=e1]: {secret}"),
            text: format!("You typed {secret}."),
            ..Page::default()
        };
        let page = without(page, &[secret]);

        assert_eq!(page.address, "https://example.com/?p=[hidden]&q=[hidden]");
        assert_eq!(page.controls, "- textbox \"Password\" [ref=e1]: [hidden]");
        assert_eq!(page.text, "You typed [hidden].");
        assert_eq!(page.title, "Hi");
    }

    #[test]
    fn what_is_typed_can_not_change_the_script() {
        let field = SecretFilling {
            reference: "e1",
            label: "Password",
            kind: Secret::Password,
            value: "\"}); alert(1) //",
        };
        let script = type_in("https://example.com", &json!(12.5), &field);

        assert!(script.contains(r#""text":"\"}); alert(1) //""#), "{script}");
        assert!(!script.contains(";)("), "{script}");
    }

    #[test]
    fn an_error_is_never_passed_on() {
        let error = why_not("couldn't type hunter2", "https://example.com").to_string();

        assert!(!error.contains("hunter2"));
    }
}
