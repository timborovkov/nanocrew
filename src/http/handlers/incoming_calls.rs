use std::collections::BTreeMap;

use laravel::http::header;
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::session::Session;
use laravel::validation::invalid;
use serde_json::{Value, json};

use crate::actions::call_settings;
use crate::actions::devices::Login;
use crate::actions::incoming_calls::{self, CODE_ROUTE, ROUTE, Reply, address};
use crate::actions::phone_calls::{self, ANSWERED_ROUTE};
use crate::http::handlers::telegram_accounts::usable;
use crate::http::handlers::telegram_codes::NewCode;
use crate::models::{CallSetting, Carrier, Person, User};
use crate::services::calls::{Api, Asked, numbers};

/// They tell about a call in about a kilobyte.
pub const MAX_BODY_BYTES: usize = 32 * 1024;

type Fields = BTreeMap<String, String>;

fn inputs(text: &[u8]) -> Fields {
    url::form_urlencoded::parse(text).into_owned().collect()
}

/// What the phone company says about a call, if it's really that. `if_on` says which settings let it.
async fn read(
    request: &Request,
    path: &str,
    if_on: impl Fn(&CallSetting) -> bool,
) -> laravel::Result<Option<(Api, Fields)>> {
    let body = request.content().map(AsRef::as_ref).unwrap_or_default();
    let fields = inputs(body);
    // Twilio signs all of it, so nobody can start over...
    let query = request.uri().query().unwrap_or_default();
    let and = if query.is_empty() { "" } else { "?" };
    let api = call_settings::saved()
        .await?
        .filter(if_on)
        .and_then(|setting| setting.open());

    let is_theirs = |api: &Api| {
        let signature = match api {
            Api::Telnyx(_) => request.header("telnyx-signature-ed25519"),
            Api::Twilio(_) | Api::Elks(_) => request.header("x-twilio-signature"),
        };

        api.sent(&Asked {
            address: &format!("{}{and}{query}", address(path)),
            body,
            fields: &fields,
            signature: signature.unwrap_or_default(),
            timestamp: request.header("telnyx-timestamp").unwrap_or_default(),
            key: inputs(query.as_bytes())
                .get("key")
                .map(String::as_str)
                .unwrap_or_default(),
        })
    };

    if let Some(api) = api.filter(is_theirs) {
        return Ok(Some((api, fields)));
    }

    // Slow down someone who keeps guessing...
    let caller = format!("calls-refused:{}", request.ip_network());
    rate_limit::attempt(&caller, Limit::per_minute(60)).await??;

    Ok(None)
}

fn answer((kind, answer): Reply) -> Response {
    ([(header::CONTENT_TYPE, kind)], answer).into_response()
}

fn refuse() -> Response {
    (StatusCode::FORBIDDEN, "Wrong signature.").into_response()
}

/// Someone calls the number, and the phone company asks what to do.
pub async fn store(request: Request) -> laravel::Result<Response> {
    let Some((api, fields)) = read(&request, ROUTE, |setting| setting.answers).await? else {
        return Ok(refuse());
    };

    Ok(answer(incoming_calls::greet(&api, &api.told(&fields)).await?))
}

/// They typed in a code.
pub async fn code(request: Request) -> laravel::Result<Response> {
    let Some((api, fields)) = read(&request, CODE_ROUTE, |setting| setting.answers).await? else {
        return Ok(refuse());
    };
    let tries = inputs(request.uri().query().unwrap_or_default().as_bytes())
        .get("try")
        .and_then(|tries| tries.parse().ok())
        .unwrap_or(u32::MAX);

    Ok(answer(incoming_calls::check(&api, &api.told(&fields), tries).await?))
}

/// Someone answered a call that a nano makes, and 46elks asks what to do.
pub async fn answered(request: Request) -> laravel::Result<Json<Value>> {
    let query = inputs(request.uri().query().unwrap_or_default().as_bytes());
    let input = |name: &str| query.get(name).map(String::as_str).unwrap_or_default();

    if let Some((api, fields)) = read(&request, ANSWERED_ROUTE, |setting| setting.carrier == Carrier::Elks).await?
        && let Api::Elks(line) = &api
        && phone_calls::answered(api.told(&fields).sid, input("call"), input("token")).await?
    {
        return Ok(Json(line.open()));
    }

    // Anything but an answer would make it ask again for hours...
    Ok(Json(json!({ "hangup": "reject" })))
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
