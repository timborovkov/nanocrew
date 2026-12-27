use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::{ValidRequest, invalid};

use crate::actions::confirmations::{Confirmation, Purpose};
use crate::actions::devices::Login;
use crate::actions::payments::{self, SecurityCodes};
use crate::actions::runs::{self, Answer};
use crate::models::{Nano, NanoPolicy, Person, User};

/// A yes to one payment, from its card.
#[laravel::input]
#[validate(authorize(NanoPolicy::manage, route))]
pub struct AgreedPayment {
    /// The message the call is in.
    pub message_id: u64,
    #[validate(required)]
    pub calls: Vec<String>,
    /// The one on the card, if the page asks for it. It's never saved.
    #[validate(max_length(10))]
    pub security_code: Option<String>,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    session: Session,
    nano: Nano,
    input: ValidRequest<AgreedPayment>,
) -> laravel::Result<Redirect> {
    let person = Person::from(&user);
    let confirmation = Confirmation::of(&user, &session, input.request(), Purpose::Pay);
    let gone = || laravel::abort_with(409, "That request isn’t waiting any more.");

    let Some(asked) = payments::waiting(&nano, person, input.message_id).await? else {
        return Err(gone());
    };
    let code = match (asked.wants_code, input.security_code.as_deref()) {
        (true, typed) => match payments::read_code(typed.unwrap_or_default()) {
            Some(code) => Some(code),
            None => invalid!(security_code => "Enter the three or four digits on your card."),
        },
        (false, _) => None,
    };

    let answer = async || {
        // Looked at again here, because another payment there may have failed meanwhile...
        if payments::is_first(person, &asked.site).await? {
            confirmation.ensure().await?;
        }

        runs::record_answer(&nano, person, input.message_id, &input.calls, Answer::Payment).await
    };

    if !Login::of(&session).transaction(answer).await? {
        return Err(gone());
    }

    // Only now, so a code never waits for an answer that wasn't saved...
    if let Some(code) = code {
        laravel::resolve::<SecurityCodes>().await?.keep(asked.run_id, code);
    }

    runs::go_on(&nano, person, Answer::Payment).await?;

    Ok(Redirect::back())
}
