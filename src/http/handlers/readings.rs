use axum::body::Body;
use futures_util::StreamExt;
use laravel::http::{Response, StatusCode};
use laravel::prelude::*;
use laravel::session::Session;
use serde_json::{Value, json};

use crate::actions::devices::{self, Login};
use crate::actions::readings::{self, Started, Unread, Wanted};
use crate::actions::{chats, side_chats};
use crate::models::{
    ChatId, Group, GroupMessage, GroupPolicy, Nano, NanoPolicy, Person, SideChat, SideChatPolicy, User,
};
use crate::services::voice::Failure;

/// Only which message it is, because what's read is what the server has saved.
#[laravel::input]
#[validate(authorize(NanoPolicy::manage, route))]
pub struct NewReading {
    #[validate(max_length(60))]
    pub key: String,
    /// Where the text goes, if they read that just now.
    #[validate(max_length(2300))]
    pub told: Option<String>,
}

/// The same, for a message in another chat with a nano.
#[laravel::input]
#[validate(authorize(SideChatPolicy::manage, route))]
pub struct NewSideChatReading {
    #[validate(max_length(60))]
    pub key: String,
    #[validate(max_length(2300))]
    pub told: Option<String>,
}

/// The same, for a message in a group.
#[laravel::input]
#[validate(authorize(GroupPolicy::manage, route))]
pub struct NewGroupReading {
    #[validate(max_length(60))]
    pub key: String,
    #[validate(max_length(2300))]
    pub told: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct NewSample {
    #[validate(max_length(200))]
    pub voice: Option<String>,
    #[validate(max_length(2300))]
    pub told: Option<String>,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    nano: Nano,
    session: Session,
    Valid(input): Valid<NewReading>,
) -> laravel::Result<Response> {
    let text = chats::answer(&nano, &user, &input.key)
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    read(&user, &session, &text, &nano, input.told.as_deref()).await
}

/// Read what a nano said in another chat.
pub async fn side_chat(
    Authenticated(user): Authenticated<User>,
    chat: SideChat,
    session: Session,
    Valid(input): Valid<NewSideChatReading>,
) -> laravel::Result<Response> {
    let nano = side_chats::nano_in(ChatId::Side(chat.id))
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let text = chats::answer(&nano, &user, &input.key)
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    read(&user, &session, &text, &nano, input.told.as_deref()).await
}

/// Read what a nano said in a group.
pub async fn group(
    Authenticated(user): Authenticated<User>,
    group: Group,
    session: Session,
    Valid(input): Valid<NewGroupReading>,
) -> laravel::Result<Response> {
    let id: Option<u64> = input.key.strip_prefix("message-").and_then(|id| id.parse().ok());
    let message = GroupMessage::query()
        .filter(GroupMessage::group_id.eq(group.id))
        .filter(GroupMessage::id.eq(id.unwrap_or_default()))
        .first()
        .await?;
    // One without a nano is a person's, or its nano was deleted and has no voice any more...
    let (message, nano_id) = message
        .and_then(|message| message.nano_id.map(|id| (message, id)))
        .ok_or_else(|| laravel::abort(404))?;
    let nano = Nano::find_or_fail(nano_id).await?;

    read(&user, &session, &message.text, &nano, input.told.as_deref()).await
}

async fn read(
    user: &User,
    session: &Session,
    text: &str,
    nano: &Nano,
    told: Option<&str>,
) -> laravel::Result<Response> {
    let started = readings::start(user, &Login::of(session), text, Wanted::Of(nano), told).await?;

    Ok(answer(started))
}

/// Let them hear a voice before they pick it.
pub async fn sample(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(input): Valid<NewSample>,
) -> laravel::Result<Response> {
    let started = readings::sample(&user, &Login::of(&session), input.voice, input.told.as_deref()).await?;

    Ok(answer(started))
}

fn answer(started: Result<Started, Unread>) -> Response {
    match started {
        Ok(started) => Json(started).into_response(),
        Err(Unread::Moved(speaker)) => refusal(
            StatusCode::CONFLICT,
            &json!({ "message": "The text would go somewhere else now, so it wasn't sent.", "speaker": speaker }),
        ),
        Err(Unread::NotSetUp(reason)) => {
            refusal(StatusCode::CONFLICT, &json!({ "message": reason, "in_settings": true }))
        }
        Err(Unread::Empty) => refusal(
            StatusCode::CONFLICT,
            &json!({ "message": "There are no words to read in this one." }),
        ),
    }
}

/// The sound of one piece, as it comes in from the provider.
pub async fn show(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Params((id, index)): Params<(String, usize)>,
    request: Request,
) -> laravel::Result<Response> {
    let login = Login::of(&session);
    let sound = readings::piece(&user, &login, &id, index)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let range = request.header("range").and_then(part);

    // Safari only plays something that has a length, so it asks for parts...
    if sound.is_finished() || range.is_some_and(|range| range != (0, None)) {
        return Ok(match sound.whole().await {
            Ok((kind, whole)) => cut(whole, range, kind.mime()),
            Err(failure) => failed(failure),
        });
    }

    let kind = match sound.started().await {
        Ok(kind) => kind,
        Err(failure) => return Ok(failed(failure)),
    };
    let logged_out = devices::until_logged_out(Person::from(&user), login.device_id());
    let body = Body::from_stream(sound.stream(kind).take_until(Box::pin(logged_out)));

    Ok(with_headers(StatusCode::OK, kind.mime(), body))
}

pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params(id): Params<String>,
) -> laravel::Result<StatusCode> {
    readings::stop(&user, &id).await?;

    Ok(StatusCode::NO_CONTENT)
}

/// The first and the last byte that a browser asks for.
fn part(range: &str) -> Option<(usize, Option<usize>)> {
    let (first, last) = range.strip_prefix("bytes=")?.split_once('-')?;

    Some((first.parse().ok()?, last.parse().ok()))
}

fn cut(whole: Vec<u8>, range: Option<(usize, Option<usize>)>, mime: &str) -> Response {
    let length = whole.len();
    let Some((first, last)) = range.filter(|(first, _)| *first < length) else {
        return with_headers(StatusCode::OK, mime, whole.into());
    };
    let last = last.unwrap_or(length).min(length - 1).max(first);

    with_headers(StatusCode::PARTIAL_CONTENT, mime, whole[first..=last].to_vec().into())
        .with_header("content-range", format!("bytes {first}-{last}/{length}"))
}

fn with_headers(status: StatusCode, mime: &str, body: Body) -> Response {
    (status, body).into_response().with_headers([
        ("content-type", mime),
        ("accept-ranges", "bytes"),
        ("x-content-type-options", "nosniff"),
        ("cache-control", "private, no-store"),
    ])
}

fn failed(
    Failure {
        reason, in_settings, ..
    }: Failure,
) -> Response {
    refusal(
        StatusCode::BAD_GATEWAY,
        &json!({ "message": reason, "in_settings": in_settings }),
    )
}

fn refusal(status: StatusCode, body: &Value) -> Response {
    (status, Json(body)).into_response()
}
