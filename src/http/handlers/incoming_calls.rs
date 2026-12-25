use std::collections::BTreeMap;

use laravel::http::header;
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::session::Session;
use laravel::validation::invalid;
use serde_json::{Value, json};

use crate::actions::call_settings;
use crate::actions::devices::Login;
use crate::actions::incoming_calls::{self, CODE_ROUTE, ROUTE, Ringing, address};
use crate::http::handlers::telegram_accounts::usable;
use crate::http::handlers::telegram_codes::NewCode;
use crate::models::{Person, User};
use crate::services::calls::numbers;

/// Twilio tells about a call in about a kilobyte.
pub const MAX_BODY_BYTES: usize = 32 * 1024;

/// What Twilio says about a call, if it's really Twilio.
async fn read(request: &Request, signed_for: &str) -> laravel::Result<Option<BTreeMap<String, String>>> {
    let fields: BTreeMap<String, String> = request
        .content()
        .map(|body| url::form_urlencoded::parse(body).into_owned().collect())
        .unwrap_or_default();
    let api = call_settings::saved()
        .await?
        .filter(|setting| setting.answers)
        .and_then(|setting| setting.open());
    let signature = request.header("x-twilio-signature").unwrap_or_default();

    if api.is_some_and(|api| api.signed(signed_for, &fields, signature)) {
        return Ok(Some(fields));
    }

    // Slow down someone who keeps guessing...
    let caller = format!("calls-refused:{}", request.ip_network());
    rate_limit::attempt(&caller, Limit::per_minute(60)).await??;

    Ok(None)
}

fn answer(twiml: String) -> Response {
    ([(header::CONTENT_TYPE, "text/xml; charset=utf-8")], twiml).into_response()
}

fn refuse() -> Response {
    (StatusCode::FORBIDDEN, "Wrong signature.").into_response()
}

fn ringing(fields: &BTreeMap<String, String>) -> Ringing<'_> {
    let read = |name: &str| fields.get(name).map(String::as_str).unwrap_or_default();

    Ringing {
        sid: read("CallSid"),
        from: read("From"),
    }
}

/// Someone calls the number, and Twilio asks what to do.
pub async fn store(request: Request) -> laravel::Result<Response> {
    let Some(fields) = read(&request, &address(ROUTE)).await? else {
        return Ok(refuse());
    };

    Ok(answer(incoming_calls::greet(&ringing(&fields)).await?))
}

/// They typed in a code.
pub async fn code(request: Request) -> laravel::Result<Response> {
    // It's signed too, so nobody can start over...
    let query = request.uri().query().unwrap_or_default().to_owned();
    let Some(fields) = read(&request, &format!("{}?{query}", address(CODE_ROUTE))).await? else {
        return Ok(refuse());
    };
    let tries = query
        .strip_prefix("try=")
        .and_then(|tries| tries.parse().ok())
        .unwrap_or(u32::MAX);
    let digits = fields.get("Digits").map(String::as_str).unwrap_or_default();

    Ok(answer(incoming_calls::check(&ringing(&fields), digits, tries).await?))
}

#[laravel::input]
#[validate(authenticated)]
pub struct NewLink {
    pub nano_id: u64,
    #[validate(required, max_length(40))]
    pub number: String,
}

/// Let someone call a nano from their phone.
///
/// The code is in this answer and nowhere else. A redirect would have to leave it in the session.
pub async fn link(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(input): Valid<NewLink>,
) -> laravel::Result<Json<Value>> {
    let nano = usable(&user, input.nano_id).await?;
    let Some(number) = numbers::read(&input.number) else {
        invalid!("number" => "Write the number with a plus and its country, such as +4915112345678.");
    };
    let person = Person::from(&user);
    let code = incoming_calls::link(&Login::of(&session), person, &nano, &number)
        .await?
        .ok_or_else(|| laravel::abort_with(409, "Nanos can’t be called here."))?;

    Ok(Json(json!({ "code": code })))
}

/// Have another nano answer.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(input): Valid<NewCode>,
) -> laravel::Result<Redirect> {
    let nano = usable(&user, input.nano_id).await?;
    incoming_calls::switch(&Login::of(&session), Person::from(&user), &nano).await?;

    Ok(Redirect::back())
}

pub async fn destroy(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    incoming_calls::unlink(Person::from(&user)).await?;

    Ok(Redirect::back())
}
