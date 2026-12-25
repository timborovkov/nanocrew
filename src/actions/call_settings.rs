//! How nanos make phone calls. Only whoever runs the install sets it up, and it's off until then.

use laravel::crypt::{decrypt_string, encrypt_string};
use laravel::http::client::reqwest::Url;
use laravel::model::{create, update};

use crate::actions::devices::Login;
use crate::actions::{incoming_calls, phone_calls};
use crate::models::{CallSetting, Person, PhoneCall, User};
use crate::services::calls::numbers;
use crate::services::chat_apps::Refusal;
use crate::services::twilio::{Api, Keys};
use crate::services::voice::realtime;

/// Where Twilio opens the line, after `/api`.
pub const LINE: &str = "/calls/line";

/// What's wrong with a choice, by the field it's about.
pub struct BadChoice {
    pub field: Field,
    pub problem: String,
}

#[derive(Clone, Copy, Debug)]
pub enum Field {
    Token,
    Number,
    Allowed,
    Refused,
    Model,
    Answers,
}

pub struct Choice<'a> {
    pub account: &'a str,
    /// Left out to keep the one that's saved.
    pub token: Option<&'a str>,
    pub number: &'a str,
    pub allowed: &'a str,
    pub refused: &'a str,
    pub model: &'a str,
    pub most_minutes: u32,
    pub most_a_day: u32,
    pub shared: bool,
    pub answers: bool,
}

pub async fn saved() -> laravel::Result<Option<CallSetting>> {
    CallSetting::query().order_by(CallSetting::id.asc()).first().await
}

/// What this person's nanos may call with, if there's something.
pub async fn for_person(person: Person) -> laravel::Result<Option<CallSetting>> {
    let Some(setting) = saved().await? else {
        return Ok(None);
    };
    let may_use = setting.shared || User::runs_install(person.id()).await?;

    Ok(may_use.then_some(setting))
}

/// Where Twilio can reach this server. None if it can't, because it only opens encrypted lines.
pub fn line() -> Option<Url> {
    let config = laravel::config();
    let app = config.app.url.trim_end_matches('/').strip_prefix("https://")?;

    Url::parse(&format!("wss://{app}/api{LINE}")).ok()
}

impl CallSetting {
    /// None if the token can't be read any more, which happens after `APP_KEY` changes.
    pub fn open(&self) -> Option<Api> {
        Some(Api::new(Keys {
            account: self.account.clone(),
            token: decrypt_string(&self.encrypted_token).ok()?,
            number: self.number.clone(),
            since: 0,
        }))
    }

    /// Whether it's still the account that a call was made with.
    pub fn is_of(&self, call: &PhoneCall) -> bool {
        self.account == call.account
    }
}

/// Call like this from now on, or say why that can't work.
pub async fn choose(login: &Login, choice: Choice<'_>) -> laravel::Result<Result<(), BadChoice>> {
    let bad = |field, problem: &str| {
        Ok(Err(BadChoice {
            field,
            problem: problem.to_owned(),
        }))
    };
    let before = saved().await?;
    let account = choice.account.trim();
    let token = match choice.token.map(str::trim).filter(|token| !token.is_empty()) {
        Some(token) => token.to_owned(),
        None => {
            let kept = before
                .as_ref()
                // A token for one account is none for another...
                .filter(|before| before.account == account)
                .and_then(|before| decrypt_string(&before.encrypted_token).ok());

            match kept {
                Some(token) => token,
                None => return bad(Field::Token, "Twilio needs the auth token of this account."),
            }
        }
    };
    let Some(number) = numbers::read(choice.number) else {
        return bad(
            Field::Number,
            "Write the number with a plus and its country, such as +4915112345678.",
        );
    };
    let allowed = match numbers::beginnings(choice.allowed) {
        Ok(allowed) if allowed.is_empty() => {
            return bad(
                Field::Allowed,
                "Say how numbers have to begin, such as +49. Without that, nobody can be called.",
            );
        }
        Ok(allowed) => allowed.join(" "),
        Err(wrong) => {
            return bad(
                Field::Allowed,
                &format!("“{wrong}” isn’t the beginning of a number, such as +49."),
            );
        }
    };
    let refused = match numbers::beginnings(choice.refused) {
        Ok(refused) => refused.join(" "),
        Err(wrong) => {
            return bad(
                Field::Refused,
                &format!("“{wrong}” isn’t the beginning of a number, such as +49900."),
            );
        }
    };

    if !realtime::MODELS.iter().any(|(id, _)| *id == choice.model) {
        return bad(Field::Model, "Choose one of these.");
    }

    let keys = Keys {
        account: account.to_owned(),
        token,
        number: number.clone(),
        since: 0,
    };

    if let Some(problem) = keys.problem() {
        return bad(Field::Token, problem);
    }

    let encrypted_token = encrypt_string(&keys.token)?;

    match Api::new(keys.clone()).can_call().await {
        Ok(Ok(())) => {}
        Ok(Err(problem)) => return bad(Field::Number, problem),
        Err(Refusal::BadToken) => return bad(Field::Token, "Twilio doesn’t take this account and token."),
        Err(refusal) => return bad(Field::Token, &phone_calls::explain(&refusal)),
    }

    let api = Api::new(keys);
    let address = incoming_calls::address(incoming_calls::ROUTE);

    if choice.answers {
        if line().is_none() {
            return bad(
                Field::Answers,
                "Twilio can’t reach this server. Its address, APP_URL, has to begin with https://.",
            );
        }

        if let Err(refusal) = api.answer_at(&address).await {
            return bad(Field::Answers, &phone_calls::explain(&refusal));
        }
    }

    // The number it was before may be another one...
    let is_left = |before: &&CallSetting| {
        before.answers && (!choice.answers || before.number != number || before.account != account)
    };

    if let Some(before) = before.as_ref().filter(is_left) {
        leave(before).await;
    }

    // Nobody can hang up any more once the token for that is gone...
    if before.as_ref().is_some_and(|before| before.account != account) {
        phone_calls::hang_up_all().await?;
    }

    login
        .transaction(async || {
            match saved().await? {
                Some(mut setting) => {
                    update!(setting {
                        account: account,
                        encrypted_token: encrypted_token,
                        number: number,
                        allowed: allowed,
                        refused: refused,
                        model: choice.model,
                        most_minutes: choice.most_minutes,
                        most_a_day: choice.most_a_day,
                        shared: choice.shared,
                        answers: choice.answers,
                    })
                    .await?;
                }
                None => {
                    create!(CallSetting {
                        account: account,
                        encrypted_token: encrypted_token,
                        number: number,
                        allowed: allowed,
                        refused: refused,
                        model: choice.model,
                        most_minutes: choice.most_minutes,
                        most_a_day: choice.most_a_day,
                        shared: choice.shared,
                        answers: choice.answers,
                    })
                    .await?;
                }
            }

            Ok(())
        })
        .await?;

    Ok(Ok(()))
}

/// Have Twilio not ask us about calls to its number any more.
async fn leave(setting: &CallSetting) {
    if let Some(api) = setting.open()
        && let Err(refusal) = api
            .stop_answering_at(&incoming_calls::address(incoming_calls::ROUTE))
            .await
    {
        // We refuse such calls anyway...
        tracing::warn!(
            why = phone_calls::explain(&refusal),
            "Twilio still sends calls to a number here"
        );
    }
}

/// Turn it off, and forget the token. Calls that are going on end first.
pub async fn turn_off() -> laravel::Result<()> {
    if let Some(setting) = saved().await?.filter(|setting| setting.answers) {
        leave(&setting).await;
    }

    phone_calls::hang_up_all().await?;

    CallSetting::query().delete().await?;

    Ok(())
}
