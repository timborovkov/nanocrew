//! People who call their nanos. They're known by the phone they call from and a code that they type in, because
//! anyone can make a call look like it comes from another number.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use laravel::container::singleton;
use laravel::crypt::{decrypt_string, encrypt_string};
use laravel::db;
use laravel::http::client::reqwest::Url;
use laravel::http::header::HeaderValue;
use laravel::model::{create, update};
use laravel::task;
use subtle::ConstantTimeEq;
use tokio::sync::mpsc::channel;
use tokio::time::Instant;

use crate::actions::devices::Login;
use crate::actions::live_voice::{self, Caller, LiveTalks};
use crate::actions::{audit, call_settings, phone_calls, spaces};
use crate::models::{About, CallLink, CallSetting, Did, Nano, Person, User};
use crate::services::calls::incoming::{Answer, CODE_DIGITS, Said, TO_NANO, patch};
use crate::services::calls::live::{Opening, Openings};
use crate::services::calls::talk::Phone;
use crate::services::calls::{Api, Told, numbers};
use crate::services::voice::live::Page;

/// The paths without the `/api` in front.
pub const ROUTE: &str = "/calls/incoming";
pub const CODE_ROUTE: &str = "/calls/incoming/code";

/// After this many wrong codes in a row, only a new code helps. One in a million is right.
const MOST_WRONG: u32 = 20;
/// How often someone can try in one call.
const TRIES: u32 = 3;
/// How long the phone company may take to open the line.
const OPENS_WITHIN: Duration = Duration::from_secs(30);
/// How much can wait on its way.
const WAITING: usize = 256;

/// Whom to connect once the line is open, by a token that's good for one time.
#[derive(Clone, Default)]
pub struct Expected {
    callers: Arc<Mutex<HashMap<String, Coming>>>,
}

struct Coming {
    since: Instant,
    sid: String,
    caller: Caller,
}

impl Expected {
    fn add(&self, sid: &str, caller: Caller) -> String {
        let token = laravel::str::random(40);
        let mut callers = self.callers.lock().unwrap_or_else(PoisonError::into_inner);
        callers.retain(|_, coming| coming.since.elapsed() < OPENS_WITHIN);
        callers.insert(
            token.clone(),
            Coming {
                since: Instant::now(),
                sid: sid.to_owned(),
                caller,
            },
        );
        drop(callers);

        token
    }

    /// Telnyx may call the same call something else on the line, so then only the token counts.
    fn take(&self, sid: Option<&str>, token: &str) -> Option<Caller> {
        let mut callers = self.callers.lock().unwrap_or_else(PoisonError::into_inner);
        let coming = callers.remove(token)?;
        drop(callers);

        (sid.is_none_or(|sid| coming.sid == sid) && coming.since.elapsed() < OPENS_WITHIN).then_some(coming.caller)
    }
}

#[singleton]
async fn expected() -> laravel::Result<Expected> {
    Ok(Expected::default())
}

/// The address of one of the paths, as the phone company gets it.
pub fn address(path: &str) -> String {
    format!("{}/api{path}", laravel::config().app.url.trim_end_matches('/'))
}

fn code_address(tries: u32) -> String {
    format!("{}?try={tries}", address(CODE_ROUTE))
}

/// What they're answered, with what that is.
pub type Reply = (HeaderValue, String);

/// Someone calls. Only someone who said that they would is asked for more.
pub async fn greet(api: &Api, call: &Told<'_>) -> laravel::Result<Reply> {
    if links(call.from).await?.is_empty() {
        return Ok(api.put(&Answer::Say(Said::NotForYou)));
    }

    Ok(api.put(&Answer::AskCode {
        say: Said::AskCode,
        then: &code_address(1),
    }))
}

/// They typed this. If it's right, their nano comes to the phone.
pub async fn check(api: &Api, call: &Told<'_>, tries: u32) -> laravel::Result<Reply> {
    let Some(link) = matching(call.from, call.digits).await? else {
        if tries >= TRIES || links(call.from).await?.is_empty() {
            return Ok(api.put(&Answer::Say(Said::Goodbye)));
        }

        return Ok(api.put(&Answer::AskCode {
            say: Said::WrongCode,
            then: &code_address(tries + 1),
        }));
    };
    let Some(line) = call_settings::line() else {
        return Ok(api.put(&Answer::Say(Said::NotForYou)));
    };

    connect(api, call, &link, &line).await
}

/// Whoever this code belongs to, on this phone.
async fn matching(number: &str, code: &str) -> laravel::Result<Option<CallLink>> {
    if code.len() != CODE_DIGITS {
        return Ok(None);
    }

    let mut right = None;
    let mut tried = Vec::new();

    for link in links(number).await? {
        // Counted before it's compared, so that many calls at once don't get more tries...
        let may_try = update!(count_of(&link, link.wrong) { wrong: link.wrong + 1 }).await? > 0;
        let is_right = decrypt_string(&link.encrypted_code)
            .is_ok_and(|expected| expected.as_bytes().ct_eq(code.as_bytes()).into());

        if may_try {
            tried.push(link.clone());
        }

        if may_try && is_right {
            right = Some(link);
        }
    }

    if let Some(right) = &right {
        for link in &tried {
            // Whoever shares the phone didn't get theirs wrong...
            let wrong = if link.id == right.id { 0 } else { link.wrong };
            update!(count_of(link, link.wrong + 1) { wrong: wrong }).await?;
        }
    }

    Ok(right)
}

/// This link, if nobody else counted meanwhile.
fn count_of(link: &CallLink, wrong: u32) -> db::Builder<CallLink> {
    CallLink::query()
        .filter(CallLink::id.eq(link.id))
        .filter(CallLink::wrong.eq(wrong))
}

/// Those who call from this phone, may use the number, and have tries left.
async fn links(number: &str) -> laravel::Result<Vec<CallLink>> {
    let Some(number) = numbers::read(number) else {
        return Ok(Vec::new());
    };
    let found = CallLink::query()
        .filter(CallLink::number.eq(number))
        .filter(CallLink::wrong.lt(MOST_WRONG))
        .get()
        .await?;
    let mut links = Vec::new();

    for link in found {
        if setting(Person::from(&link)).await?.is_some() {
            links.push(link);
        }
    }

    Ok(links)
}

/// How this person can call their nanos, if they can.
async fn setting(person: Person) -> laravel::Result<Option<CallSetting>> {
    Ok(call_settings::for_person(person)
        .await?
        .filter(|setting| setting.answers))
}

async fn connect(api: &Api, call: &Told<'_>, link: &CallLink, line: &Url) -> laravel::Result<Reply> {
    let person = Person::from(link);
    let nano = match link.nano_id {
        Some(id) => Nano::find(id).await?.filter(|nano| nano.archived_at.is_none()),
        None => None,
    };
    let (Some(nano), Some(setting), Some(user)) = (nano, setting(person).await?, User::find(person.id()).await?) else {
        return Ok(api.put(&Answer::Say(Said::Nobody)));
    };

    if spaces::role(person, nano.space_id).await?.is_none() {
        return Ok(api.put(&Answer::Say(Said::NotYours)));
    }

    let (connection, key) = match phone_calls::voice_key(person).await? {
        Ok(found) => found,
        Err(_) => return Ok(api.put(&Answer::Say(Said::NoVoice))),
    };
    let most = Duration::from_secs(u64::from(setting.most_minutes) * 60);
    let caller = match live_voice::on_the_phone(user, nano, &connection, key, &setting.model, most).await? {
        Ok(caller) => caller,
        Err(why) => return Ok(api.put(&Answer::Say(Said::Other(format!("{why} Goodbye."))))),
    };
    let token = laravel::resolve::<Expected>().await?.add(call.sid, caller);

    if let Api::Elks(_) = api {
        laravel::resolve::<Openings>().await?.add(Opening {
            sid: call.sid.to_owned(),
            number: call.from.to_owned(),
            call: TO_NANO.to_owned(),
            token: token.clone(),
        });
    }

    Ok(api.put(&Answer::Connect { line, token: &token }))
}

/// The line is open. Have their nano speak on it, until that's over.
pub async fn carry(sid: Option<&str>, token: &str, phone: Phone) -> laravel::Result<()> {
    let Some(caller) = laravel::resolve::<Expected>().await?.take(sid, token) else {
        // Closing the line ends the call too...
        return Ok(());
    };
    let (hears, heard) = channel(WAITING);
    let (says, said) = channel(WAITING);
    let patched = task::spawn(patch(phone, hears, said));
    let mut page = Page { heard, says };
    let done = live_voice::answer(caller, &mut page).await;
    drop(page);
    patched.await?;

    done
}

/// How someone can call their nano, for the page where they choose it.
#[derive(serde::Serialize)]
pub struct Shown {
    number: String,
    nano_id: Option<u64>,
    /// Too many wrong codes were typed in.
    is_locked: bool,
}

pub async fn shown(person: Person) -> laravel::Result<Option<Shown>> {
    Ok(of(person).await?.map(|link| Shown {
        is_locked: link.wrong >= MOST_WRONG,
        nano_id: link.nano_id,
        number: link.number,
    }))
}

pub async fn of(person: Person) -> laravel::Result<Option<CallLink>> {
    CallLink::query()
        .filter(CallLink::user_id.eq(person.id()))
        .first()
        .await
}

/// Let someone call this nano from this phone. Returns the code to type in, which nobody can see again. None if
/// they can't call here at all.
pub async fn link(login: &Login, person: Person, nano: &Nano, number: &str) -> laravel::Result<Option<String>> {
    if setting(person).await?.is_none() {
        return Ok(None);
    }

    let code = login
        .transaction(async || {
            let taken: Vec<_> = CallLink::query()
                .filter(CallLink::number.eq(number.to_owned()))
                .filter(CallLink::user_id.ne(person.id()))
                .get()
                .await?
                .iter()
                .filter_map(|link| decrypt_string(&link.encrypted_code).ok())
                .collect();
            let code = loop {
                let code = random_code();

                // Two people who share a phone are told apart by it...
                if !taken.contains(&code) {
                    break code;
                }
            };
            CallLink::query()
                .filter(CallLink::user_id.eq(person.id()))
                .delete()
                .await?;
            create!(CallLink {
                user_id: person.id(),
                nano_id: Some(nano.id),
                number: number,
                encrypted_code: encrypt_string(&code)?,
                wrong: 0_u32,
            })
            .await?;

            audit::by(person, Did::ChatLinked)
                .detail("phone")
                .about(About::Nano, nano.id)
                .save()
                .await?;

            Ok(code)
        })
        .await?;

    Ok(Some(code))
}

fn random_code() -> String {
    loop {
        // Every digit is as likely as any other...
        let digits: String = laravel::str::random(128)
            .chars()
            .filter(char::is_ascii_digit)
            .take(CODE_DIGITS)
            .collect();

        if digits.len() == CODE_DIGITS {
            return digits;
        }
    }
}

/// Another nano answers from now on.
pub async fn switch(login: &Login, person: Person, nano: &Nano) -> laravel::Result<()> {
    login
        .transaction(async || {
            update!(CallLink::query().filter(CallLink::user_id.eq(person.id())) { nano_id: Some(nano.id) }).await?;

            audit::by(person, Did::ChatSwitched)
                .detail("phone")
                .about(About::Nano, nano.id)
                .save()
                .await?;

            Ok(())
        })
        .await
}

/// Nobody can call their nanos any more. If someone is on the phone, that ends.
pub async fn unlink(person: Person) -> laravel::Result<()> {
    CallLink::query()
        .filter(CallLink::user_id.eq(person.id()))
        .delete()
        .await?;
    laravel::resolve::<LiveTalks>().await?.end_call(person);

    audit::by(person, Did::ChatUnlinked).detail("phone").save().await?;

    Ok(())
}
