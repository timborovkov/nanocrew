use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;
use serde_json::json;

use crate::actions::audit;
use crate::actions::call_settings::{self, BadChoice, Choice, Field};
use crate::actions::devices::Login;
use crate::actions::incoming_calls;
use crate::models::{Carrier, Did, InstallPolicy, Person, User};
use crate::services::voice::realtime;

#[laravel::input]
#[validate(authorize(InstallPolicy::manage))]
pub struct CallChoice {
    /// Twilio, unless it says something else.
    pub carrier: Option<Carrier>,
    /// Telnyx tells it by itself.
    #[validate(max_length(100))]
    pub account: Option<String>,
    /// Left out to keep the one it has, which nobody can read again.
    #[validate(max_length(200))]
    pub token: Option<String>,
    #[validate(max_length(200))]
    pub public_key: Option<String>,
    #[validate(required, max_length(40))]
    pub number: String,
    #[validate(required, max_length(1000))]
    pub allowed: String,
    #[validate(max_length(1000))]
    pub refused: Option<String>,
    #[validate(required, max_length(100))]
    pub model: String,
    #[validate(between(2, 60))]
    pub most_minutes: u32,
    #[validate(between(1, 200))]
    pub most_a_day: u32,
    /// Whether the others on this install may use it too.
    pub shared: Option<bool>,
    /// Whether people can call their nanos on this number.
    pub answers: Option<bool>,
}

/// Everyone sees whether their nanos can call people, and only the install's owner can change it.
pub async fn show(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let manages = user.can(InstallPolicy::manage, ()).await?;
    let person = Person::from(&user);
    let setting = call_settings::for_person(person).await?;
    let models: Vec<_> = realtime::MODELS
        .iter()
        .map(|(id, name)| json!({ "id": id, "name": name }))
        .collect();

    Ok(inertia::render(
        "Settings/Calls",
        props! {
            is_on => setting.is_some(),
            // The number to call, if someone can...
            answers_on => setting.as_ref().filter(|setting| setting.answers).map(|setting| setting.number.clone()),
            // Everyone who speaks there should know who carries it...
            carried_by => setting.as_ref().map(|setting| setting.carrier.name()),
            phone => incoming_calls::shown(person).await?,
            current => setting.filter(|_| manages),
            models => models,
            can_be_reached => call_settings::line().is_some(),
            manages => manages,
        },
    ))
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(input): Valid<CallChoice>,
) -> laravel::Result<Redirect> {
    let choice = Choice {
        carrier: input.carrier.unwrap_or_default(),
        account: input.account.as_deref().unwrap_or_default(),
        token: input.token.as_deref(),
        public_key: input.public_key.as_deref().unwrap_or_default(),
        number: &input.number,
        allowed: &input.allowed,
        refused: input.refused.as_deref().unwrap_or_default(),
        model: &input.model,
        most_minutes: input.most_minutes,
        most_a_day: input.most_a_day,
        shared: input.shared.unwrap_or(false),
        answers: input.answers.unwrap_or(false),
    };

    if let Err(BadChoice { field, problem }) = call_settings::choose(&Login::of(&session), choice).await? {
        match field {
            Field::Token => invalid!("token" => problem),
            Field::Number => invalid!("number" => problem),
            Field::Allowed => invalid!("allowed" => problem),
            Field::Refused => invalid!("refused" => problem),
            Field::Model => invalid!("model" => problem),
            Field::Answers => invalid!("answers" => problem),
        }
    }

    audit::by(&user, Did::ServiceSetUp).detail("calls").save().await?;

    Ok(redirect!(show))
}

/// Turn it off.
pub async fn destroy(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    user.authorize(InstallPolicy::manage, ()).await?;
    call_settings::turn_off().await?;

    audit::by(&user, Did::ServiceRemoved).detail("calls").save().await?;

    Ok(redirect!(show))
}
