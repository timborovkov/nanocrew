use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;

use crate::actions::audit;
use crate::actions::devices::Login;
use crate::actions::payment_cards::{self, Access, BadCard, Typed};
use crate::http::handlers::saved_logins;
use crate::models::{About, Did, PaymentCard, PaymentCardPolicy, User};

#[laravel::input]
#[validate(authenticated)]
pub struct NewCard {
    #[validate(required, max_length(60))]
    pub name: String,
    #[validate(required, max_length(40))]
    pub number: String,
    #[validate(required, max_length(10))]
    pub expiry: String,
    #[validate(required, max_length(100))]
    pub holder: String,
    pub all_nanos: bool,
    #[validate(max_items(1000))]
    pub nano_ids: Vec<u64>,
}

#[laravel::input]
#[validate(authorize(PaymentCardPolicy::manage, route))]
pub struct EditCard {
    #[validate(required, max_length(60))]
    pub name: String,
    /// Leave these out to keep the saved ones.
    #[validate(max_length(40))]
    pub number: Option<String>,
    #[validate(max_length(10))]
    pub expiry: Option<String>,
    #[validate(max_length(100))]
    pub holder: Option<String>,
    pub all_nanos: bool,
    #[validate(max_items(1000))]
    pub nano_ids: Vec<u64>,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(input): Valid<NewCard>,
) -> laravel::Result<Redirect> {
    let typed = Typed {
        name: &input.name,
        number: Some(&input.number),
        expiry: Some(&input.expiry),
        holder: Some(&input.holder),
    };
    let access = Access {
        all_nanos: input.all_nanos,
        nano_ids: &input.nano_ids,
    };

    let page = saved(payment_cards::add(&user, &Login::of(&session), &typed, &access).await?)?;
    audit::by(&user, Did::CardSaved).save().await?;

    Ok(page)
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    payment_card: PaymentCard,
    session: Session,
    Valid(input): Valid<EditCard>,
) -> laravel::Result<Redirect> {
    let typed = Typed {
        name: &input.name,
        number: input.number.as_deref(),
        expiry: input.expiry.as_deref(),
        holder: input.holder.as_deref(),
    };
    let access = Access {
        all_nanos: input.all_nanos,
        nano_ids: &input.nano_ids,
    };

    let page = saved(payment_cards::change(&payment_card, &Login::of(&session), &typed, &access).await?)?;
    audit::by(&user, Did::CardChanged)
        .about(About::PaymentCard, payment_card.id)
        .save()
        .await?;

    Ok(page)
}

pub async fn destroy(Authenticated(user): Authenticated<User>, payment_card: PaymentCard) -> laravel::Result<Redirect> {
    user.authorize(PaymentCardPolicy::manage, &payment_card).await?;

    let id = payment_card.id;
    payment_cards::remove(payment_card).await?;

    audit::by(&user, Did::CardDeleted)
        .about(About::PaymentCard, id)
        .save()
        .await?;

    Ok(redirect!(saved_logins::index))
}

fn saved(result: Result<(), BadCard>) -> laravel::Result<Redirect> {
    match result {
        Ok(()) => Ok(redirect!(saved_logins::index)),
        Err(BadCard::Name) => invalid!(name => "Give it a name without the number in it, because your nanos see that."),
        Err(BadCard::Number) => invalid!(number => "That isn’t a card’s number. Look whether a digit is wrong."),
        Err(BadCard::Expiry) => invalid!(expiry => "Enter the month and year on the card, such as 04/29."),
        Err(BadCard::Expired) => invalid!(expiry => "This card is past that date."),
        Err(BadCard::Holder) => invalid!(holder => "Enter the name on the card."),
        Err(BadCard::Incomplete) => {
            invalid!(expiry => "Enter the date and the name again too, because it’s another card now.")
        }
        Err(BadCard::TooMany) => invalid!(number => "You have as many cards as fit here. Remove one first."),
    }
}
