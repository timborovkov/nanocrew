//! What it takes for a nano to pay with a card its owner keeps here: which page and card their yes is for, what
//! was paid before, and the security code while it's on its way. That one is only ever in memory.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use laravel::container::singleton;
use laravel::model::create;
use laravel::time::{Timestamp, ToSpan};
use regex::Regex;
use serde::Serialize;
use serde_json::Value;

use crate::actions::invites::hash;
use crate::actions::{passkeys, payment_cards, sso};
use crate::models::{AskedPayment, Nano, Payment, PaymentCard, PaymentStatus, Person, Run, RunStatus, User};
use crate::services::approvals::{Payments, Site};
use crate::services::sandbox::{CardField, CardPart, Checkout, OpenPage, Sandbox};

/// For how long a nano asks before it does anything on a site where a card was typed. Many keep the card, and
/// then one more click can buy something.
const REMEMBERED_FOR: i64 = 30;
/// How long a security code waits for its run. That goes on right away, unless something else is under way.
const CODE_LASTS: Duration = Duration::from_secs(30 * 60);
/// How many lines with an amount the card shows.
const MAX_AMOUNTS: usize = 12;
const MAX_LINE_CHARS: usize = 200;
/// Longer than any amount with its currency.
const MAX_AMOUNT_CHARS: usize = 30;
const MAX_AMOUNT_LETTERS: usize = 6;

const ALONE: &str =
    "Use pay by itself, without other calls in the same step, so your owner sees the page as it's paid on.";
pub const CHANGED: &str = "The page or the card changed since your owner was asked, so nothing was typed or paid. Read the page \
    again, and ask again if it still fits.";
pub const NO_CODE: &str = "The security code your owner entered is gone, because the server restarted. Nothing was typed or \
    paid. Ask again.";
/// Why a click asks on a site that would usually go without.
pub const PAID_HERE: &str = "A payment card was used here before, or for this request. The site may have kept it, so this could \
    buy something.";

/// Look at what a nano wants to pay, before its owner is asked. Says why not if they shouldn't be.
pub async fn ask(
    nano: &Nano,
    person: Person,
    arguments: &Value,
    page: Option<&OpenPage>,
    is_alone: bool,
) -> laravel::Result<Result<AskedPayment, String>> {
    let no = |reason: &str| Ok(Err(reason.to_owned()));

    if !is_alone {
        return no(ALONE);
    }

    let Some(card) = card(nano, person, arguments).await? else {
        return no("There's no such card. See list_payment_cards.");
    };

    if payment_cards::is_expired(&card) {
        return no(
            "This card is past its date, or can't be read any more. Ask your owner to change it in Settings, under Keychain.",
        );
    }

    let Some(page) = page else {
        return no("No page is open. Open the one where you pay first.");
    };
    let Some(site) = page
        .site()
        .filter(|site| arguments["site"].as_str().and_then(Site::of) == Site::of(site))
    else {
        return no("The open page isn't on that site. Read the page again.");
    };
    let fields = fields(arguments);

    if let Some(reason) = wrong_fields(&fields) {
        return no(reason);
    }

    let checkout = Checkout {
        site: &site,
        page: "",
        fields: &fields,
        button: button(arguments),
    };

    if let Some(reason) = page.why_not_pay(&checkout) {
        return Ok(Err(reason));
    }

    let claimed = arguments["amount"].as_str().unwrap_or_default();
    let label = checkout.button.1;
    let Some(amount) = read_amount(claimed) else {
        return no("Give the amount as the page has it, with its currency, such as €23.90.");
    };

    if !amounts_in(page.text())
        .chain(amounts_in(label))
        .any(|on_page| on_page == amount)
    {
        return no(
            "That amount isn't on the page. Give the total as the page has it now. If the page doesn't say what it \
                   costs, ask your owner to pay themselves, with request_takeover.",
        );
    }

    let (amounts, more_amounts) = lines_with_amounts(page.text());

    Ok(Ok(AskedPayment {
        card: card.id,
        version: version(&card),
        name: card.name,
        brand: card.brand,
        last_four: card.last_four,
        site,
        title: shorten(page.title()),
        amounts,
        more_amounts,
        page: page.stands_for(),
    }))
}

/// Whether the page and the card are what the owner saw.
pub async fn is_still(
    asked: &AskedPayment,
    nano: &Nano,
    person: Person,
    arguments: &Value,
    page: Option<&OpenPage>,
) -> laravel::Result<bool> {
    let is_same_page = page.is_some_and(|page| page.stands_for() == asked.page);

    Ok(is_same_page && has_same_card(asked, nano, person, arguments).await?)
}

async fn has_same_card(asked: &AskedPayment, nano: &Nano, person: Person, arguments: &Value) -> laravel::Result<bool> {
    let card = card(nano, person, arguments).await?;

    Ok(card.is_some_and(|card| card.id == asked.card && version(&card) == asked.version))
}

/// Stands for what's saved in a card.
pub fn version(card: &PaymentCard) -> String {
    hash(&card.encrypted_details)
}

/// The card a call names, if the nano may use it for this person.
pub async fn card(nano: &Nano, person: Person, arguments: &Value) -> laravel::Result<Option<PaymentCard>> {
    let usable = payment_cards::usable(nano, person).await?;

    Ok(usable
        .into_iter()
        .find(|card| Some(card.id) == arguments["card"].as_u64()))
}

/// The fields a call names, as the browser needs them.
pub fn fields(arguments: &Value) -> Vec<CardField<'_>> {
    arguments["fields"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|field| {
            Some(CardField {
                reference: field["target"].as_str()?,
                label: field["label"].as_str()?,
                part: match field["what"].as_str()? {
                    "number" => CardPart::Number,
                    "expiry" => CardPart::Expiry,
                    "expiry_month" => CardPart::ExpiryMonth,
                    "expiry_year" => CardPart::ExpiryYear,
                    "security_code" => CardPart::SecurityCode,
                    "name" => CardPart::Name,
                    _ => return None,
                },
            })
        })
        .collect()
}

pub fn button(arguments: &Value) -> (&str, &str) {
    let button = &arguments["button"];

    (
        button["target"].as_str().unwrap_or_default(),
        button["label"].as_str().unwrap_or_default(),
    )
}

fn wrong_fields(fields: &[CardField<'_>]) -> Option<&'static str> {
    let is_twice = fields
        .iter()
        .enumerate()
        .any(|(at, field)| fields[..at].iter().any(|other| other.part == field.part));

    if is_twice {
        return Some("Each part of the card goes in one field only.");
    }

    (!fields.iter().any(|field| field.part == CardPart::Number)).then_some(
        "Name the field for the card's number too. If the page has none, there's nothing to fill in: ask your owner to \
         pay themselves, with request_takeover.",
    )
}

pub fn wants_code(arguments: &Value) -> bool {
    fields(arguments)
        .iter()
        .any(|field| field.part == CardPart::SecurityCode)
}

/// Every amount in a text, in hundredths, however it's written.
fn amounts_in(text: &str) -> impl Iterator<Item = u64> {
    static NUMBERS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\d(?:[\d.,'’\u{a0}\u{202f} ]*\d)?").expect("a pattern"));

    NUMBERS.find_iter(text).filter_map(|found| hundredths(found.as_str()))
}

fn read_amount(claimed: &str) -> Option<u64> {
    let letters = claimed.chars().filter(|character| character.is_alphabetic()).count();
    let is_short = claimed.chars().count() <= MAX_AMOUNT_CHARS && letters <= MAX_AMOUNT_LETTERS;
    let mut amounts = amounts_in(claimed);
    let amount = amounts.next().filter(|_| is_short)?;

    amounts.next().is_none().then_some(amount)
}

/// What follows the last point or comma are cents if it's one or two digits.
fn hundredths(number: &str) -> Option<u64> {
    let cents = number
        .rfind(['.', ','])
        .filter(|at| matches!(number.len() - at, 2 | 3))
        .map(|at| (&number[..at], &number[at + 1..]));
    let (whole, cents) = cents.unwrap_or((number, "00"));
    let whole: String = whole.chars().filter(char::is_ascii_digit).collect();
    let cents: u64 = format!("{cents:0<2}").parse().ok()?;

    whole.parse::<u64>().ok()?.checked_mul(100)?.checked_add(cents)
}

/// The lines of a page that have an amount: a number with a currency beside it, or with two decimals. The last
/// ones, because that's where a total is, and how many there are before them. `type_card.js` goes by the same.
fn lines_with_amounts(text: &str) -> (Vec<String>, usize) {
    static MONEY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?:\p{Sc}|\b(?:[A-Z]{3}|kr\.?|Fr\.?|Rs\.?))\s?\d",
            r"|\d\s?(?:\p{Sc}|(?:[A-Z]{3}|zł|kr|Kč|Ft|лв)\b)",
            r"|\d[.,]\d{2}[.,]?(?:[^\d.,]|$)",
        ))
        .expect("a pattern")
    });
    let mut lines: Vec<_> = text
        .lines()
        .map(str::trim)
        .filter(|line| MONEY.is_match(line))
        .map(shorten)
        .collect();

    let left_out = lines.len().saturating_sub(MAX_AMOUNTS);

    (lines.split_off(left_out), left_out)
}

fn shorten(line: &str) -> String {
    match line.char_indices().nth(MAX_LINE_CHARS) {
        Some((end, _)) => format!("{}…", &line[..end]),
        None => line.to_owned(),
    }
}

/// A payment as the card asks for it.
#[derive(Clone, Serialize)]
pub struct Asked {
    /// The card, as its owner knows it.
    name: String,
    brand: String,
    last_four: String,
    pub site: String,
    title: String,
    amounts: Vec<String>,
    more_amounts: usize,
    /// What the button on the page says.
    button: String,
    /// Whether the page also asks for the security code, which its owner enters for this one payment.
    wants_code: bool,
    /// What was paid at this site before, newest first.
    before: Vec<Before>,
    /// How they can show that it's them, if they have to. That's for the first payment at a site.
    confirm: Option<ShowIt>,
    #[serde(skip)]
    pub is_outdated: bool,
}

#[derive(Clone, Serialize)]
struct Before {
    amount: String,
    purchase: String,
    status: PaymentStatus,
    created_at: Timestamp,
}

#[derive(Clone, Serialize)]
struct ShowIt {
    has_password: bool,
    has_passkey: bool,
    provider: Option<String>,
}

pub async fn on_card(asked: &AskedPayment, nano: &Nano, person: Person, arguments: &Value) -> laravel::Result<Asked> {
    let before = Payment::query()
        .filter(Payment::user_id.eq(person.id()))
        .filter(Payment::site.eq(asked.site.as_str()))
        .filter(Payment::status.ne(PaymentStatus::NotTyped))
        .order_by(Payment::id.desc())
        .limit(3)
        .get()
        .await?;

    Ok(Asked {
        name: asked.name.clone(),
        brand: asked.brand.clone(),
        last_four: asked.last_four.clone(),
        site: asked.site.clone(),
        title: asked.title.clone(),
        amounts: asked.amounts.clone(),
        more_amounts: asked.more_amounts,
        button: button(arguments).1.to_owned(),
        wants_code: wants_code(arguments),
        confirm: if before.is_empty() {
            Some(how_to_show_it(person).await?)
        } else {
            None
        },
        before: before
            .into_iter()
            .map(|payment| Before {
                amount: payment.amount,
                purchase: payment.purchase,
                status: payment.status,
                created_at: payment.created_at,
            })
            .collect(),
        is_outdated: !has_same_card(asked, nano, person, arguments).await?,
    })
}

async fn how_to_show_it(person: Person) -> laravel::Result<ShowIt> {
    let user = User::find_or_fail(person.id()).await?;
    let provider = match sso::current().await? {
        Some(setting) if sso::account(&user, &setting).await?.is_some() => Some(setting.name),
        _ => None,
    };

    Ok(ShowIt {
        has_password: user.has_password,
        has_passkey: passkeys::origin_to_use(&user).await?.is_some(),
        provider,
    })
}

/// Whether someone never paid at a site before. Then being logged in isn't enough for a yes, or whoever copied
/// their cookies could have a nano type their card on a site of its own.
pub async fn is_first(person: Person, site: &str) -> laravel::Result<bool> {
    let before = Payment::query()
        .filter(Payment::user_id.eq(person.id()))
        .filter(Payment::site.eq(site))
        .filter(Payment::status.ne(PaymentStatus::NotTyped));

    Ok(before.count().await? == 0)
}

/// What the rules need to know about payments. Also keeps the numbers out of what the browser says from now on.
pub async fn paid(nano: &Nano, run: Option<&Run>) -> laravel::Result<Payments> {
    let since = laravel::now().timestamp() - (24 * REMEMBERED_FOR).hours();
    let all = Payment::query()
        .filter(Payment::nano_id.eq(nano.id))
        .filter(Payment::status.ne(PaymentStatus::NotTyped))
        .get()
        .await?;

    let ids: Vec<u64> = all.iter().filter_map(|payment| payment.payment_card_id).collect();

    if !ids.is_empty() {
        let cards = PaymentCard::query().filter(PaymentCard::id.is_in(ids)).get().await?;
        let numbers = cards
            .iter()
            .filter_map(|card| payment_cards::number(card).ok())
            .collect();

        laravel::resolve::<Sandbox>()
            .await?
            .hide_numbers(&nano.sandbox, numbers);
    }

    Ok(Payments {
        sites: all
            .iter()
            .filter(|payment| payment.created_at >= since)
            .flat_map(|payment| [Some(payment.site.as_str()), payment.landed_at.as_deref()])
            .flatten()
            .filter_map(Site::of)
            .collect(),
        for_this: match run.filter(|run| !run.chain.is_empty()) {
            Some(run) => {
                let these = Payment::query()
                    .filter(Payment::chain.eq(run.chain.as_str()))
                    .filter(Payment::status.ne(PaymentStatus::NotTyped));

                these.count().await? > 0
            }
            None => false,
        },
    })
}

/// Write a payment down before anything is typed.
pub async fn begin(
    nano: &Nano,
    run: &Run,
    asked: &AskedPayment,
    amount: &str,
    purchase: &str,
) -> laravel::Result<Payment> {
    create!(Payment {
        user_id: run.user_id,
        nano_id: nano.id,
        payment_card_id: asked.card,
        chain: run.chain.as_str(),
        site: asked.site.as_str(),
        card: format!("{} ({} {})", asked.name, asked.brand, asked.last_four),
        amount: amount,
        purchase: purchase,
        status: PaymentStatus::Began,
    })
    .await
}

pub async fn note(payment: &Payment, status: PaymentStatus, landed_at: Option<String>) -> laravel::Result<()> {
    Payment::query()
        .filter(Payment::id.eq(payment.id))
        .update()
        .status(status)
        .landed_at(landed_at)
        .await?;

    Ok(())
}

/// The latest payments a nano made for this person.
pub async fn latest(nano: &Nano, person: Person) -> laravel::Result<Vec<Payment>> {
    Payment::query()
        .filter(Payment::nano_id.eq(nano.id))
        .filter(Payment::user_id.eq(person.id()))
        .order_by(Payment::id.desc())
        .limit(10)
        .get()
        .await
}

/// A yes to one payment, on its way to the browser. It has no `Debug`, because of the code.
#[derive(Clone)]
pub struct Agreed {
    pub payment: AskedPayment,
    pub security_code: Option<String>,
}

/// The security codes people entered on a card, until the run they're for goes on. Never saved, so a restart
/// loses them, and then the nano has to ask again.
#[derive(Clone, Default)]
pub struct SecurityCodes {
    waiting: Arc<Mutex<HashMap<u64, (Instant, String)>>>,
}

impl SecurityCodes {
    pub fn keep(&self, run_id: u64, code: String) {
        let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        waiting.insert(run_id, (Instant::now(), code));
        drop(waiting);

        let codes = self.clone();
        tokio::spawn(async move {
            tokio::time::sleep(CODE_LASTS).await;
            codes.drop_old();
        });
    }

    /// It can be had once.
    pub fn take(&self, run_id: u64) -> Option<String> {
        self.drop_old();
        let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);

        waiting.remove(&run_id).map(|(_, code)| code)
    }

    fn drop_old(&self) {
        let mut waiting = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        waiting.retain(|_, (since, _)| since.elapsed() < CODE_LASTS);
    }
}

#[singleton]
async fn security_codes() -> laravel::Result<SecurityCodes> {
    Ok(SecurityCodes::default())
}

/// The payment that waits in a message, for whoever it's for.
pub struct Waiting {
    pub run_id: u64,
    pub site: String,
    pub wants_code: bool,
}

pub async fn waiting(nano: &Nano, person: Person, message_id: u64) -> laravel::Result<Option<Waiting>> {
    let run = Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .filter(Run::user_id.eq(person.id()))
        .filter(Run::status.eq(RunStatus::Waiting))
        .filter(Run::waits_in.eq(message_id))
        .first()
        .await?;

    Ok(run.and_then(|run| {
        let item = run
            .review
            .iter()
            .flat_map(|items| items.iter())
            .find_map(|item| Some((item.payment.as_ref()?.site.clone(), wants_code(&item.arguments))));

        item.map(|(site, wants_code)| Waiting {
            run_id: run.id,
            site,
            wants_code,
        })
    }))
}

/// The three or four digits on a card.
pub fn read_code(typed: &str) -> Option<String> {
    let code = typed.trim();

    (matches!(code.len(), 3 | 4) && code.bytes().all(|byte| byte.is_ascii_digit())).then(|| code.to_owned())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn an_amount_is_the_same_however_it_is_written() {
        for text in ["€23.90", "23,90 €", "EUR 23.90", "23.9", "Total: 23,90"] {
            assert_eq!(amounts_in(text).collect::<Vec<_>>(), [2390], "{text}");
        }

        for text in ["1,234.50", "1.234,50", "1 234,50", "1'234.50", "1234.5"] {
            assert_eq!(amounts_in(text).collect::<Vec<_>>(), [123_450], "{text}");
        }

        assert_eq!(read_amount("$1,000"), Some(100_000));
        assert_eq!(read_amount("US$ 10"), Some(1000));

        for text in ["", "free", "10 or 20 €", "€5, which your owner agreed to"] {
            assert_eq!(read_amount(text), None, "{text}");
        }
    }

    #[test]
    fn the_card_shows_the_lines_with_amounts() {
        let page = "Order 1234\nTea €4.00\nShipping\n4.90 EUR\nTotal €8.90\nCall 030 1234";

        assert_eq!(lines_with_amounts(page).0, ["Tea €4.00", "4.90 EUR", "Total €8.90"]);

        // Nothing is left out without a word...
        let (shown, left_out) = lines_with_amounts(&"€1\n".repeat(50));
        assert_eq!((shown.len(), left_out), (MAX_AMOUNTS, 38));

        for line in [
            "1 299 kr",
            "kr 1299",
            "49 zł",
            "Total 23.90",
            "Fr. 12",
            "Rs. 500",
            "23,90",
            "It costs 23.90.",
        ] {
            assert_eq!(lines_with_amounts(line).0, [line]);
        }

        for line in ["Order 1234", "Call 030 1234", "On 12.04.2026", "3 krabs"] {
            assert!(lines_with_amounts(line).0.is_empty(), "{line}");
        }
    }

    #[test]
    fn a_call_names_each_part_once_and_the_number_always() {
        let call = |parts: &[&str]| {
            let fields: Vec<_> = parts
                .iter()
                .map(|part| json!({ "target": "e1", "label": "Card", "what": part }))
                .collect();

            json!({ "fields": fields })
        };

        assert!(wrong_fields(&fields(&call(&["number", "expiry", "security_code"]))).is_none());
        assert!(wrong_fields(&fields(&call(&["expiry"]))).is_some());
        assert!(wrong_fields(&fields(&call(&["number", "number"]))).is_some());
        assert!(wants_code(&call(&["number", "security_code"])));
        assert!(!wants_code(&call(&["number"])));
    }

    #[test]
    fn a_code_counts_once() {
        let codes = SecurityCodes::default();
        codes
            .waiting
            .lock()
            .expect("it was there")
            .insert(7, (Instant::now(), "123".to_owned()));

        assert_eq!(codes.take(8), None);
        assert_eq!(codes.take(7).as_deref(), Some("123"));
        assert_eq!(codes.take(7), None);
        assert_eq!(read_code(" 123 ").as_deref(), Some("123"));
        assert_eq!(read_code("12"), None);
        assert_eq!(read_code("12a"), None);
    }
}
