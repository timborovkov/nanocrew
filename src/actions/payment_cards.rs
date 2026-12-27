//! The payment cards someone keeps here for their nanos. A nano only ever hears which there are. The number goes
//! from here to `Sandbox::pay` and nowhere else, and a security code is never saved at all.

use std::sync::LazyLock;

use laravel::crypt::{decrypt_string, encrypt_string};
use laravel::db;
use laravel::model::create;
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::actions::devices::Login;
use crate::actions::keychain::own_nanos;
use crate::models::{Nano, PaymentCard, Person, User};
use crate::services::feed::Feed;
use crate::services::sandbox::CardDetails;

const MAX_CARDS: u64 = 50;

/// A card as its owner sees it. Its number never comes back.
#[derive(Serialize)]
pub struct SavedCard {
    id: u64,
    name: String,
    brand: String,
    last_four: String,
    /// Whether it's past its date or can't be read any more, which is all that's said about that.
    expired: bool,
    all_nanos: bool,
    nano_ids: Vec<u64>,
}

/// What someone typed for a card. What they leave out stays as it was saved.
pub struct Typed<'a> {
    pub name: &'a str,
    pub number: Option<&'a str>,
    /// As in `04/29`.
    pub expiry: Option<&'a str>,
    pub holder: Option<&'a str>,
}

pub struct Access<'a> {
    pub all_nanos: bool,
    pub nano_ids: &'a [u64],
}

/// What's wrong with a card, by the field it's about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadCard {
    Name,
    Number,
    Expiry,
    Expired,
    Holder,
    /// Another number needs all the rest again.
    Incomplete,
    TooMany,
}

/// What's saved of a card, encrypted. It has no `Debug`, so nothing logs it.
#[derive(Clone, Serialize, Deserialize)]
struct Saved {
    number: String,
    month: u8,
    year: u16,
    holder: String,
}

pub async fn cards(person: impl Into<Person>) -> laravel::Result<Vec<SavedCard>> {
    let cards = of(person.into()).await?;

    Ok(cards
        .into_iter()
        .map(|card| SavedCard {
            id: card.id,
            expired: is_expired(&card),
            all_nanos: card.all_nanos,
            nano_ids: card.nanos.iter().map(|nano| nano.id).collect(),
            name: card.name,
            brand: card.brand,
            last_four: card.last_four,
        })
        .collect())
}

pub async fn add(
    person: impl Into<Person>,
    session: &Login,
    typed: &Typed<'_>,
    access: &Access<'_>,
) -> laravel::Result<Result<(), BadCard>> {
    let user_id = person.into().id();
    let saved = match put_together(typed, None) {
        Ok(saved) => saved,
        Err(problem) => return Ok(Err(problem)),
    };
    let nano_ids = own_nanos(user_id, access.nano_ids).await?;
    let details = seal(&saved)?;

    session
        .transaction(async || {
            let had = PaymentCard::query().filter(PaymentCard::user_id.eq(user_id));

            if had.count().await? >= MAX_CARDS {
                return Ok(Err(BadCard::TooMany));
            }

            let card = create!(PaymentCard {
                user_id: user_id,
                name: typed.name.trim(),
                brand: brand(&saved.number),
                last_four: last_four(&saved.number),
                encrypted_details: details.as_str(),
                all_nanos: access.all_nanos,
            })
            .await?;
            card.nanos().sync(&nano_ids).await?;
            tell(user_id).await?;

            Ok(Ok(()))
        })
        .await
}

pub async fn change(
    card: &PaymentCard,
    session: &Login,
    typed: &Typed<'_>,
    access: &Access<'_>,
) -> laravel::Result<Result<(), BadCard>> {
    let nano_ids = own_nanos(card.user_id, access.nano_ids).await?;

    session
        .transaction(async || {
            let now = PaymentCard::query()
                .filter(PaymentCard::id.eq(card.id))
                .lock_for_update()
                .first_or_fail()
                .await?;
            let saved = match put_together(typed, read(&now).ok()) {
                Ok(saved) => saved,
                Err(problem) => return Ok(Err(problem)),
            };
            // A new one also ends what its owner was asked about the old one...
            let is_same = typed.number.is_none() && typed.expiry.is_none() && typed.holder.is_none();
            let details = if is_same { now.encrypted_details } else { seal(&saved)? };

            PaymentCard::query()
                .filter(PaymentCard::id.eq(card.id))
                .update()
                .name(typed.name.trim())
                .brand(brand(&saved.number))
                .last_four(last_four(&saved.number))
                .encrypted_details(details)
                .all_nanos(access.all_nanos)
                .await?;
            card.nanos().sync(&nano_ids).await?;
            tell(card.user_id).await?;

            Ok(Ok(()))
        })
        .await
}

pub async fn remove(card: PaymentCard) -> laravel::Result<()> {
    let user_id = card.user_id;
    card.delete().await?;

    tell(user_id).await
}

/// Everything someone keeps here.
pub async fn of(person: Person) -> laravel::Result<Vec<PaymentCard>> {
    PaymentCard::query()
        .with(PaymentCard::nanos)
        .filter(PaymentCard::user_id.eq(person.id()))
        .order_by(PaymentCard::id.asc())
        .get()
        .await
}

/// The cards a nano may use when it works for this person. Nobody's run ever gets someone else's.
pub async fn usable(nano: &Nano, person: Person) -> laravel::Result<Vec<PaymentCard>> {
    let cards = of(person).await?;

    Ok(cards
        .into_iter()
        .filter(|card| card.all_nanos || card.nanos.iter().any(|known| known.id == nano.id))
        .collect())
}

/// Read what's secret, right before it's typed.
pub fn open(card: &PaymentCard, security_code: Option<String>) -> laravel::Result<CardDetails> {
    let saved = read(card)?;

    Ok(CardDetails {
        number: saved.number,
        month: saved.month,
        year: saved.year,
        holder: saved.holder,
        security_code,
    })
}

/// Whether it's of no use any more. One that can't be read, say because the app's key is another one, isn't either.
pub fn is_expired(card: &PaymentCard) -> bool {
    read(card).map_or(true, |saved| is_over(saved.month, saved.year))
}

/// Only for `Sandbox::hide_numbers`.
pub fn number(card: &PaymentCard) -> laravel::Result<String> {
    Ok(read(card)?.number)
}

fn read(card: &PaymentCard) -> laravel::Result<Saved> {
    let details = decrypt_string(&card.encrypted_details)?;

    // The error could say what's in there...
    serde_json::from_str(&details).map_err(|_| laravel::Error::msg("A saved payment card can't be read."))
}

fn seal(saved: &Saved) -> laravel::Result<String> {
    encrypt_string(&serde_json::to_string(saved)?)
}

fn put_together(typed: &Typed<'_>, before: Option<Saved>) -> Result<Saved, BadCard> {
    // The name is all that others get to see of it, so it can't be the number either...
    if typed.name.trim().is_empty() || holds_a_number(typed.name) {
        return Err(BadCard::Name);
    }

    let number = typed
        .number
        .map(|text| read_number(text).ok_or(BadCard::Number))
        .transpose()?;
    let expiry = typed
        .expiry
        .map(|text| read_expiry(text).ok_or(BadCard::Expiry))
        .transpose()?;

    if expiry.is_some_and(|(month, year)| is_over(month, year)) {
        return Err(BadCard::Expired);
    }

    let holder = typed.holder.map(str::trim);

    if holder.is_some_and(|holder| holder.is_empty() || holds_a_number(holder)) {
        return Err(BadCard::Holder);
    }

    if (before.is_none() || number.is_some()) && (number.is_none() || expiry.is_none() || holder.is_none()) {
        return Err(BadCard::Incomplete);
    }

    let mut saved = before.unwrap_or(Saved {
        number: String::new(),
        month: 1,
        year: 0,
        holder: String::new(),
    });

    if let Some(number) = number {
        saved.number = number;
    }

    if let Some((month, year)) = expiry {
        (saved.month, saved.year) = (month, year);
    }

    if let Some(holder) = holder {
        holder.clone_into(&mut saved.holder);
    }

    Ok(saved)
}

/// The digits of a card's number, if they add up.
fn read_number(text: &str) -> Option<String> {
    let is_plain = text
        .chars()
        .all(|character| character.is_ascii_digit() || character == '-' || character.is_whitespace());
    let digits: String = text.chars().filter(char::is_ascii_digit).collect();

    (is_plain && (12..=19).contains(&digits.len()) && adds_up(&digits)).then_some(digits)
}

/// The check digit that every card has (ISO/IEC 7812).
fn adds_up(digits: &str) -> bool {
    let sum: u32 = digits
        .bytes()
        .rev()
        .enumerate()
        .map(|(at, digit)| {
            let digit = u32::from(digit - b'0') * if at % 2 == 1 { 2 } else { 1 };

            digit / 10 + digit % 10
        })
        .sum();

    sum > 0 && sum.is_multiple_of(10)
}

/// Whether there's a card's number in a text, also with spaces or dashes in between, or right after other digits.
fn holds_a_number(text: &str) -> bool {
    static DIGITS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d(?:[ -]?\d){11,}").expect("a pattern"));

    DIGITS.find_iter(text).any(|found| {
        let digits: String = found.as_str().chars().filter(char::is_ascii_digit).collect();

        (12..=19).any(|length| (length..=digits.len()).any(|end| adds_up(&digits[end - length..end])))
    })
}

fn read_expiry(text: &str) -> Option<(u8, u16)> {
    let (month, year) = text.trim().split_once(['/', '-', '.', ' '])?;
    let month = month.trim().parse().ok().filter(|month| (1..=12).contains(month))?;
    let year = year.trim().trim_start_matches(['/', ' ']);
    let is_year = [2, 4].contains(&year.len()) && year.bytes().all(|byte| byte.is_ascii_digit());
    let year: u16 = year.parse().ok().filter(|_| is_year)?;

    Some((month, if year < 100 { 2000 + year } else { year })).filter(|(_, year)| (2000..2100).contains(year))
}

/// A card is good until the end of its month, and somewhere on earth that's a day later.
fn is_over(month: u8, year: u16) -> bool {
    let yesterday = laravel::now().date().yesterday().unwrap_or(laravel::now().date());
    let now = (i32::from(yesterday.year()), i32::from(yesterday.month()));

    (i32::from(year), i32::from(month)) < now
}

fn last_four(number: &str) -> &str {
    &number[number.len().saturating_sub(4)..]
}

/// Whose card it is, going by how its number begins.
fn brand(number: &str) -> &'static str {
    let starts = |digits: usize| {
        number
            .get(..digits)
            .and_then(|start| start.parse::<u32>().ok())
            .unwrap_or(0)
    };

    match (starts(1), starts(2), starts(3), starts(4)) {
        (4, ..) => "Visa",
        (_, 51..=55, ..) | (_, _, _, 2221..=2720) => "Mastercard",
        (_, 34 | 37, ..) => "American Express",
        (_, 65, ..) | (_, _, 644..=649, _) | (_, _, _, 6011) => "Discover",
        (_, _, _, 3528..=3589) => "JCB",
        (_, 36 | 38 | 39, ..) | (_, _, 300..=305, _) => "Diners Club",
        (_, 62, ..) => "UnionPay",
        (_, 50 | 56..=59 | 61 | 63 | 64 | 66..=69, ..) => "Maestro",
        _ => "Card",
    }
}

async fn tell(user_id: u64) -> laravel::Result<()> {
    db::after_commit(async move || {
        let user = User::find_or_fail(user_id).await?;
        laravel::resolve::<Feed>().await?.person_changed(&user);

        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_has_to_add_up() {
        for (typed, number, name) in [
            ("4242 4242 4242 4242", "4242424242424242", "Visa"),
            ("5555-5555-5555-4444", "5555555555554444", "Mastercard"),
            ("2223003122003222", "2223003122003222", "Mastercard"),
            ("3782 822463 10005", "378282246310005", "American Express"),
            ("6011111111111117", "6011111111111117", "Discover"),
            ("3566002020360505", "3566002020360505", "JCB"),
            ("36227206271667", "36227206271667", "Diners Club"),
            ("6200000000000005", "6200000000000005", "UnionPay"),
        ] {
            assert_eq!(read_number(typed).as_deref(), Some(number), "{typed}");
            assert_eq!(brand(number), name, "{typed}");
        }

        for typed in [
            "",
            "4242424242424241",
            "0000000000000000",
            "42424242",
            "4242x4242424242424",
        ] {
            assert_eq!(read_number(typed), None, "{typed}");
        }
    }

    #[test]
    fn a_date_is_a_month_and_a_year() {
        for (typed, date) in [
            ("04/29", Some((4, 2029))),
            ("4 / 2029", Some((4, 2029))),
            ("12-31", Some((12, 2031))),
            ("13/29", None),
            ("0/29", None),
            ("04", None),
            ("04/1", None),
            ("04/1999", None),
        ] {
            assert_eq!(read_expiry(typed), date, "{typed}");
        }
    }

    #[test]
    fn a_name_never_has_the_number_in_it() {
        assert!(holds_a_number("My 4242 4242 4242 4242 card"));
        assert!(holds_a_number("Visa 2027 4242 4242 4242 4242"));
        assert!(!holds_a_number("Work, since 2024"));
    }
}
