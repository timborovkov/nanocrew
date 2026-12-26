//! People who call their nanos. They're known by the phone they call from and a code that they type in, because
//! anyone can make a call look like it comes from another number.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use laravel::container::singleton;
use laravel::crypt::{decrypt_string, encrypt_string};
use laravel::db;
use laravel::http::client::reqwest::Url;
use laravel::model::{create, update};
use laravel::task;
use subtle::ConstantTimeEq;
use tokio::sync::mpsc::channel;
use tokio::time::Instant;

use crate::actions::devices::Login;
use crate::actions::live_voice::{self, Caller, LiveTalks};
use crate::actions::{call_settings, phone_calls, spaces};
use crate::models::{CallLink, CallSetting, Nano, Person, User};
use crate::services::calls::incoming::{Answer, CODE_DIGITS, patch};
use crate::services::calls::numbers;
use crate::services::calls::talk::Phone;
use crate::services::voice::live::Page;

/// The paths without the `/api` in front.
pub const ROUTE: &str = "/calls/incoming";
pub const CODE_ROUTE: &str = "/calls/incoming/code";

/// After this many wrong codes in a row, only a new code helps. One in a million is right.
const MOST_WRONG: u32 = 20;
/// How often someone can try in one call.
const TRIES: u32 = 3;
/// How long Twilio may take to open the line.
const OPENS_WITHIN: Duration = Duration::from_secs(30);
/// How much can wait on its way.
const WAITING: usize = 256;

const NOT_FOR_YOU: &str = "This number belongs to an assistant. It can't take calls. Goodbye.";
const GOODBYE: &str = "That didn't work. Goodbye.";

/// Whom to connect once Twilio has opened the line, by a token that's good for one time.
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

    fn take(&self, sid: &str, token: &str) -> Option<Caller> {
        let mut callers = self.callers.lock().unwrap_or_else(PoisonError::into_inner);
        let coming = callers.remove(token)?;
        drop(callers);

        (coming.sid == sid && coming.since.elapsed() < OPENS_WITHIN).then_some(coming.caller)
    }
}

#[singleton]
async fn expected() -> laravel::Result<Expected> {
    Ok(Expected::default())
}

/// The address of one of the paths, as Twilio gets it.
pub fn address(path: &str) -> String {
    format!("{}/api{path}", laravel::config().app.url.trim_end_matches('/'))
}

fn code_address(tries: u32) -> String {
    format!("{}?try={tries}", address(CODE_ROUTE))
}

/// A call as Twilio tells of it.
pub struct Ringing<'a> {
    pub sid: &'a str,
    pub from: &'a str,
}

/// Someone calls. Only someone who said that they would is asked for more.
pub async fn greet(Ringing { from, .. }: &Ringing<'_>) -> laravel::Result<String> {
    if links(from).await?.is_empty() {
        return Ok(Answer::Say(NOT_FOR_YOU).twiml());
    }

    Ok(Answer::AskCode {
        say: "Hello. Please enter your code.",
        then: &code_address(1),
    }
    .twiml())
}

/// They typed this. If it's right, their nano comes to the phone.
pub async fn check(ringing: &Ringing<'_>, code: &str, tries: u32) -> laravel::Result<String> {
    let Some(link) = matching(ringing.from, code).await? else {
        if tries >= TRIES || links(ringing.from).await?.is_empty() {
            return Ok(Answer::Say(GOODBYE).twiml());
        }

        return Ok(Answer::AskCode {
            say: "That code isn't right. Please try again.",
            then: &code_address(tries + 1),
        }
        .twiml());
    };
    let Some(line) = call_settings::line() else {
        return Ok(Answer::Say(NOT_FOR_YOU).twiml());
    };

    connect(ringing.sid, &link, &line).await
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

async fn connect(sid: &str, link: &CallLink, line: &Url) -> laravel::Result<String> {
    let person = Person::from(link);
    let nano = match link.nano_id {
        Some(id) => Nano::find(id).await?.filter(|nano| nano.archived_at.is_none()),
        None => None,
    };
    let (Some(nano), Some(setting), Some(user)) = (nano, setting(person).await?, User::find(person.id()).await?) else {
        return Ok(Answer::Say(
            "There's nobody to answer. Pick a nano in Nanocrew's settings, under Apps > Calls. Goodbye.",
        )
        .twiml());
    };

    if spaces::role(person, nano.space_id).await?.is_none() {
        return Ok(Answer::Say("You can't use this nano any more. Goodbye.").twiml());
    }

    let (connection, key) = match phone_calls::voice_key(person).await? {
        Ok(found) => found,
        Err(_) => {
            return Ok(Answer::Say(
                "Your nano has no voice. Connect OpenRouter in Nanocrew's settings, under Models. Goodbye.",
            )
            .twiml());
        }
    };
    let most = Duration::from_secs(u64::from(setting.most_minutes) * 60);
    let caller = match live_voice::on_the_phone(user, nano, &connection, key, &setting.model, most).await? {
        Ok(caller) => caller,
        Err(why) => return Ok(Answer::Say(&format!("{why} Goodbye.")).twiml()),
    };
    let token = laravel::resolve::<Expected>().await?.add(sid, caller);

    Ok(Answer::Connect { line, token: &token }.twiml())
}

/// Twilio opened the line. Have their nano speak on it, until that's over.
pub async fn carry(sid: &str, token: &str, phone: Phone) -> laravel::Result<()> {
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

    Ok(())
}
