//! Pays with a card its owner keeps here. It types the card and presses the button in one go, because a page
//! may charge at any point from the first digit on. The nano never gets to see the number.

use std::time::Duration;

use serde_json::{Value, json};

use super::browser::{MOVED, OpenPage, Page, shows_card, stay_on};
use super::hiding::{hide_on, shows};
use super::signing_in::{CLEAR, at, call};
use super::{Mode, Sandbox, ScreenOf};

/// Looks at the field that has the keyboard, and marks it if it's for this part of a card.
const MARK: &str = include_str!("mark_card_field.js");
/// Types all of it, or nothing that stays there.
const TYPE: &str = include_str!("type_card.js");
/// How long a page may keep the card in its fields after the button. Then they're emptied.
const PATIENCE: Duration = Duration::from_secs(8);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardPart {
    Number,
    /// Month and year in one field.
    Expiry,
    ExpiryMonth,
    ExpiryYear,
    SecurityCode,
    Name,
}

impl CardPart {
    fn word(self) -> &'static str {
        match self {
            Self::Number => "number",
            Self::Expiry => "expiry",
            Self::ExpiryMonth => "expiry_month",
            Self::ExpiryYear => "expiry_year",
            Self::SecurityCode => "security_code",
            Self::Name => "name",
        }
    }
}

/// All that's typed of a card. It has no `Debug`, so nothing logs it.
pub struct CardDetails {
    pub number: String,
    pub month: u8,
    pub year: u16,
    pub holder: String,
    /// Its owner enters it for each payment, because it's never saved.
    pub security_code: Option<String>,
}

/// A field on the page, and which part of the card goes in it.
pub struct CardField<'a> {
    pub reference: &'a str,
    pub label: &'a str,
    pub part: CardPart,
}

/// What to pay on, exactly as its owner saw it.
pub struct Checkout<'a> {
    /// Such as `https://shop.example`.
    pub site: &'a str,
    /// What `OpenPage::stands_for` said then.
    pub page: &'a str,
    pub fields: &'a [CardField<'a>],
    /// What pays: its ref and its label.
    pub button: (&'a str, &'a str),
}

/// How a payment went, as far as the browser can tell.
pub enum Paid {
    /// Nothing was typed, for this reason.
    NotTyped(String),
    /// Something was, and then it stopped before the button. The page may have read it.
    Typed(&'static str),
    /// The button was pressed. The page after it, unless that couldn't be read or showed the card.
    Pressed(Option<Page>),
    /// It may have been pressed or not.
    Unknown,
}

const ELSEWHERE: &str = "The open page changed since your owner saw it, so nothing was typed. Read it again, and ask again \
    if it still fits. If it changes all the time, use request_takeover.";

impl Sandbox {
    /// Type a card on the very page its owner saw, and press the button.
    ///
    /// All of it is one script on the computer, so if the nano is stopped meanwhile, the card still doesn't
    /// stay on the page. An error means that it isn't known how far it got.
    pub async fn pay(&self, name: &str, checkout: &Checkout<'_>, card: &CardDetails) -> laravel::Result<Paid> {
        let not_typed = |reason: &str| Ok(Paid::NotTyped(reason.to_owned()));
        self.hide_numbers(name, vec![card.number.clone()]);

        if !self.keeps_browser_apart(name).await.unwrap_or(false) {
            return not_typed("Commands on this computer can read what's typed in its browser, so nothing was typed.");
        }

        // Some sites show the number as it's typed...
        if let Err(error) = self.end_recording(name, ScreenOf::Browser).await {
            laravel::report(error);

            return not_typed("The recording of the browser couldn't be ended, so nothing was typed.");
        }

        let page = match self.page_now(name).await {
            Ok(Some(page)) if page.site().as_deref() == Some(checkout.site) && page.stands_for() == checkout.page => {
                page
            }
            Ok(_) => return not_typed(ELSEWHERE),
            Err(error) => {
                laravel::report(error);

                return not_typed("The browser couldn't say which page is open, so nothing was typed.");
            }
        };

        if let Some(reason) = page.why_not_pay(checkout) {
            return Ok(Paid::NotTyped(reason));
        }

        if let Mode::Fake(fake) = &*self.here()? {
            fake.note_card(card);

            if fake.loses_payments() {
                return Ok(Paid::Unknown);
            }

            let mut page = fake.page();
            hide_on(&mut page, &self.hidden_numbers(name));

            return Ok(Paid::Pressed((!shows(&page)).then_some(page)));
        }

        let steps = steps(checkout, card, &page);
        let typed = steps.len() - 2;
        let patience = u64::try_from(PATIENCE.as_millis())?;
        // A question the page asks blocks everything else on it...
        let clear = json!([["dialog", "dismiss"], ["eval", call(CLEAR, &json!(patience))]]);
        let after = format!("agent-browser batch --json <<'NANOCREW' >/dev/null 2>&1 8>&-\n{clear}\nNANOCREW");
        let answers = self.browse_and(name, &steps, &["--bail"], &after).await?;
        let failed = answers.iter().position(|answer| !answer.success);

        match failed {
            Some(at) if at < typed => return Ok(Paid::NotTyped(why_not(answers[at].error()).to_owned())),
            Some(at) if at == typed => {
                let error = answers[at].error();

                let paid = match stopped(error) {
                    Some(why) => Paid::Typed(why),
                    // It never began...
                    None if error.contains("nanocrew: ") => return not_typed(why_not(error)),
                    None => Paid::Unknown,
                };
                self.page_without_card(name).await;

                return Ok(paid);
            }
            Some(_) => {
                self.page_without_card(name).await;

                return Ok(Paid::Unknown);
            }
            None if answers.len() < steps.len() => return Ok(Paid::Unknown),
            None => {}
        }

        Ok(Paid::Pressed(self.page_without_card(name).await))
    }

    /// Read the page, unless it shows a card or can't say whether it does. Then the browser leaves it, because
    /// everyone in the space can watch it and take pictures of it.
    async fn page_without_card(&self, name: &str) -> Option<Page> {
        let page = self.read_page(name).await.ok();
        let looked = self.browse(name, &self.looks_for_cards(name), &[]).await;
        let is_shown = looked.map_or(true, |looked| looked.is_empty() || looked.iter().any(shows_card))
            || page.as_ref().is_some_and(shows);

        if !is_shown {
            return page;
        }

        if let Err(error) = self.act(name, &[json!(["open", "about:blank"])]).await {
            laravel::report(error);
        }

        None
    }
}

/// Look whether it's still that page, look at each field, type, press.
fn steps(checkout: &Checkout<'_>, card: &CardDetails, page: &OpenPage) -> Vec<Value> {
    let is_same = format!(
        "{}; if (window !== window.top || performance.timeOrigin !== {} || (document.body?.innerText ?? '') !== {}) \
         throw new Error({})",
        stay_on(checkout.site),
        page.began(),
        json!(page.text()),
        json!(MOVED)
    );
    let mut steps = vec![json!(["eval", is_same])];

    for field in checkout.fields {
        steps.push(json!(["focus", at(field.reference)]));
        steps.push(json!(["eval", call(MARK, &json!(field.part.word()))]));
    }

    let given = json!({
        "origin": checkout.site,
        // A number, as the page has it...
        "began": serde_json::from_str::<Value>(page.began()).unwrap_or_default(),
        "seen": page.text(),
        "moved": MOVED,
        "parts": checkout.fields.iter().map(|field| field.part.word()).collect::<Vec<_>>(),
        "number": card.number,
        "month": card.month,
        "year": card.year,
        "holder": card.holder,
        "code": card.security_code,
    });
    steps.push(json!(["eval", call(TYPE, &given)]));
    steps.push(json!(["click", at(checkout.button.0)]));

    steps
}

/// Why it stopped after it began to type. In our own words only, because the page's could repeat it.
fn stopped(error: &str) -> Option<&'static str> {
    if error.contains("nanocrew: typed amount") {
        return Some(
            "An amount on the page changed once the card was typed. So the button wasn't pressed, and the card was \
                     taken off the page again. Read it, and ask again with what it says now.",
        );
    }

    error.contains("nanocrew: typed").then_some(
        "One of the fields didn't take what goes in it. So the button wasn't pressed, and the card was taken off the page \
         again. Don't try it the same way again. Ask your owner to pay themselves, with request_takeover.",
    )
}

fn why_not(error: &str) -> &'static str {
    match error {
        _ if error.contains(MOVED) => ELSEWHERE,
        _ if error.contains("nanocrew: frame") => FRAME,
        _ if error.contains("nanocrew: in parts") => {
            "The number goes in several fields here, which doesn't work, so nothing was typed. Ask your owner to pay \
             themselves, with request_takeover."
        }
        _ if error.contains("nanocrew: no card field") => {
            "One of these fields doesn't say that it's for a card's number or security code, so nothing was typed. Look \
             whether you named the right ones. Otherwise ask your owner to pay themselves, with request_takeover."
        }
        _ if error.contains("nanocrew: locked") => {
            "One of these fields can't be typed in now, so nothing was typed. Read the page again."
        }
        _ if error.contains("nanocrew: elsewhere") => {
            "This form sends the card to another site than the one your owner saw, so nothing was typed. Ask them to pay \
             themselves, with request_takeover."
        }
        _ => "The browser couldn't use one of these fields, so nothing was typed. Read the page again.",
    }
}

pub(super) const FRAME: &str = "The card goes in a frame here, which can belong to another site, so you can't pay on this page. \
    Ask your owner to do that themselves, with request_takeover.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_error_is_never_passed_on() {
        for error in ["couldn't type 4242424242424242", "nanocrew: typed 4242424242424242"] {
            assert!(!why_not(error).contains("4242"));
            assert!(!stopped(error).unwrap_or_default().contains("4242"));
        }

        assert!(stopped("nanocrew: no card field").is_none());
        assert!(stopped("nanocrew: typed amount").is_some_and(|why| why.contains("amount")));
    }
}
