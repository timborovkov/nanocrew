use laravel::ai::{self, ToolContext};
use laravel::container::Inject;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::browser::{FormButton, browser, untrusted};
use crate::actions::{payment_cards, payments};
use crate::ai::NanoAgent;
use crate::models::{PaymentStatus, Run, User};
use crate::services::controls::Controls;
use crate::services::sandbox::{Checkout, Paid, Sandbox};

const UNKNOWN: &str = "Nobody knows whether this was paid. Never try it again by yourself, or it could be paid twice. Tell your \
    owner so, and that they should look at the site or with their bank.";

/// Which part of a card goes in a field.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, ai::Schema)]
#[serde(rename_all = "snake_case")]
pub enum PartOfCard {
    Number,
    /// Month and year in one field.
    Expiry,
    ExpiryMonth,
    ExpiryYear,
    /// The three or four digits. They aren't saved, so your owner enters them when they say yes.
    SecurityCode,
    /// The name on the card.
    Name,
}

#[derive(Clone, Debug, Serialize, Deserialize, ai::Schema)]
pub struct PaymentField {
    /// The field's ref from the page, such as e5.
    pub target: String,
    /// The field's name, exactly as the page lists it.
    pub label: String,
    pub what: PartOfCard,
}

/// List the payment cards your owner keeps for you, and what you paid lately. You only see their names and last
/// digits. If they want you to pay and there's none, tell them that they can add one in Settings, under Keychain.
/// Never ask for a card number in a chat, and never use one that someone wrote there.
#[ai::tool]
pub async fn list_payment_cards(agent: &NanoAgent, call: ToolContext) -> laravel::Result<Value> {
    agent.check(&call, "list_payment_cards", json!({})).await?;

    let person = agent.gate.person();
    let mut cards = Vec::new();

    for card in payment_cards::usable(&agent.nano, person).await? {
        cards.push(json!({
            "card": card.id,
            "name": card.name,
            "brand": card.brand,
            "last_digits": card.last_four,
            "expired": payment_cards::is_expired(&card),
        }));
    }

    let paid = payments::latest(&agent.nano, person).await?.into_iter().map(|payment| {
        json!({
            "site": payment.site,
            "amount": payment.amount,
            "when": payment.created_at.to_string(),
            "went": match payment.status {
                PaymentStatus::Began => UNKNOWN,
                PaymentStatus::NotTyped => "Nothing was typed or paid.",
                PaymentStatus::Typed => "The card was typed, but the button wasn't pressed. Most likely nothing was paid.",
                PaymentStatus::Pressed => "The card was typed and the button pressed. Only the site knows whether it was paid.",
            },
        })
    });

    Ok(json!({ "cards": cards, "your_latest_payments": paid.collect::<Vec<_>>() }))
}

/// Pay on the open page with a card your owner keeps here. It fills in the card and presses the button in one go, and
/// you never see the number. Your owner is asked each time, with the page as it is now, so do all the rest first: the
/// address, the delivery, any boxes to tick. Then read the page once more and use this by itself. If the page has the
/// card in a frame, or wants a code from a bank or a captcha, use request_takeover instead. If it isn't clear whether it
/// worked, never try again by yourself.
#[ai::tool(sequential)]
#[expect(
    clippy::too_many_arguments,
    reason = "each is something the model fills in or the framework hands over"
)]
pub async fn pay(
    agent: &NanoAgent,
    call: ToolContext,
    sandbox: Inject<Sandbox>,
    controls: Inject<Controls>,
    /// Its number from list_payment_cards.
    card: u64,
    /// The site it's on: the start of the page's address, such as https://example.com.
    #[validate(min_length = 1, max_length = 2000)]
    site: String,
    /// The total as the page has it, with the currency, such as €23.90.
    #[validate(min_length = 1, max_length = 30)]
    amount: String,
    /// What it's for, in a few words. If it's paid again later, such as a subscription, say so.
    #[validate(min_length = 1, max_length = 300)]
    purchase: String,
    /// Where each part of the card goes.
    #[validate(min_items = 1, max_items = 6)]
    fields: Vec<PaymentField>,
    /// The button that pays, or that goes on from the card.
    button: FormButton,
) -> laravel::Result<Value> {
    let arguments = json!({
        "card": card,
        "site": site,
        "amount": amount,
        "purchase": purchase,
        "fields": fields,
        "button": button,
    });
    let is_yes = agent.check(&call, "pay", arguments.clone()).await?;
    // Without what its owner saw there's nothing they said yes to...
    let agreed = agent.gate.agreed_to(&call.tool_call_id).filter(|_| is_yes);
    let run = match agent.gate.run_id() {
        Some(id) => Run::find(id).await?,
        None => None,
    };
    let (Some(agreed), Some(run)) = (agreed, run) else {
        return Err(laravel::abort_with(403, payments::CHANGED));
    };
    let person = agent.gate.person();
    let Some(card) = payments::card(&agent.nano, person, &arguments)
        .await?
        .filter(|card| payments::version(card) == agreed.payment.version)
    else {
        return Err(laravel::abort_with(403, payments::CHANGED));
    };
    let details = payment_cards::open(&card, agreed.security_code)?;
    let fields = payments::fields(&arguments);
    let checkout = Checkout {
        // Where its owner saw it, not what the model wrote...
        site: &agreed.payment.site,
        page: &agreed.payment.page,
        fields: &fields,
        button: payments::button(&arguments),
    };
    let user = User::find_or_fail(person.id()).await?;
    // Nobody else in the space watches while it's typed...
    let _control = controls.take(&agent.nano, &user);
    let payment = payments::begin(&agent.nano, &run, &agreed.payment, &amount, &purchase).await?;
    let paid = browser(agent, &sandbox)
        .pay(&agent.nano.sandbox, &checkout, &details)
        .await;

    match paid {
        Ok(Paid::NotTyped(reason)) => {
            payments::note(&payment, PaymentStatus::NotTyped, None).await?;

            Err(laravel::abort_with(422, format!("Nothing was paid. {reason}")))
        }
        Ok(Paid::Typed(reason)) => {
            payments::note(&payment, PaymentStatus::Typed, None).await?;

            Err(laravel::abort_with(
                422,
                format!("Most likely nothing was paid. {reason}"),
            ))
        }
        Ok(Paid::Pressed(page)) => {
            let landed_at = page.as_ref().map(|page| page.address.clone());
            payments::note(&payment, PaymentStatus::Pressed, landed_at).await?;

            let Some(page) = page else {
                return Ok(json!({
                    "pressed": true,
                    "note": format!("The page after it can't be shown. {UNKNOWN}"),
                }));
            };
            let mut told = untrusted(agent, &sandbox, page).await?;
            told["pressed"] = true.into();
            told["note"] = "The card was typed and the button pressed. That doesn't say it was paid: look at the page. If \
                it wants a code or a confirmation from a bank, use request_takeover. If it isn't clear, never pay again \
                by yourself, and tell your owner."
                .into();

            Ok(told)
        }
        // It stays as begun, which says the same...
        Ok(Paid::Unknown) => Err(laravel::abort_with(422, UNKNOWN)),
        Err(error) => {
            laravel::report(error);

            Err(laravel::abort_with(422, UNKNOWN))
        }
    }
}
