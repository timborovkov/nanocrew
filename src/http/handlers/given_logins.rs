use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;

use crate::actions::audit;
use crate::actions::devices::Login;
use crate::actions::keychain::{self, BadLogin, Given};
use crate::actions::runs::{self, Answer};
use crate::models::{About, Did, Nano, NanoPolicy, Person, User};

/// A login for a nano that asked for one, from the card in its chat.
#[laravel::input]
#[validate(authorize(NanoPolicy::manage, route))]
pub struct GivenLogin {
    /// The message the call is in.
    pub message_id: u64,
    #[validate(required)]
    pub calls: Vec<String>,
    /// The site on the card, which has to be the one the nano asked about.
    #[validate(required, max_length(2000))]
    pub site: String,
    /// One they have already. Otherwise the rest is a new one.
    pub login: Option<u64>,
    #[validate(max_length(500))]
    pub username: Option<String>,
    #[validate(max_length(1000))]
    pub password: Option<String>,
    pub asks: Option<bool>,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    session: Session,
    nano: Nano,
    Valid(input): Valid<GivenLogin>,
) -> laravel::Result<Redirect> {
    let given = match (input.login, &input.password) {
        (Some(id), _) => Given::Saved(id),
        (None, Some(password)) => Given::New {
            username: input.username.as_deref().unwrap_or_default(),
            password,
            asks: input.asks.unwrap_or(true),
        },
        (None, None) => invalid!(password => "Enter the password."),
    };
    let person = Person::from(&user);
    // Both or neither, so nothing is left in the keychain that no nano asked for...
    let saved = Login::of(&session)
        .transaction(async || {
            let login = match keychain::give(&nano, person, &input.site, &given).await? {
                Ok(login) => login,
                Err(problem) => return Ok(Err(problem)),
            };
            audit::by(person, Did::LoginGiven)
                .about(About::SavedLogin, login)
                .save()
                .await?;
            let answer = Answer::Login(login);

            if !runs::record_answer(&nano, person, input.message_id, &input.calls, answer).await? {
                return Err(laravel::abort_with(409, "That request isn’t waiting any more."));
            }

            Ok(Ok(answer))
        })
        .await?;

    match saved {
        Ok(answer) => {
            runs::go_on(&nano, person, answer).await?;

            Ok(Redirect::back())
        }
        Err(BadLogin::TooMany) => {
            invalid!(password => "You have as many logins as fit in your keychain. Remove one first.")
        }
        Err(_) => invalid!(password => "That login can’t be saved for this site."),
    }
}
