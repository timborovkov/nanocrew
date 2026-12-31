use laravel::prelude::*;
use laravel::session::Session;

use crate::actions::devices::Login;
use crate::actions::edited_calls::Edit;
use crate::actions::runs;
use crate::models::{Nano, NanoPolicy, Person, User};
use crate::services::mcp::forms::Filled;

#[laravel::input]
#[validate(authorize(NanoPolicy::manage, route))]
pub struct Answer {
    /// The message the calls are in.
    pub message_id: u64,
    /// The calls the owner saw, so an answer never applies to a request that replaced them.
    #[validate(required)]
    pub calls: Vec<String>,
    pub approve: bool,
    /// Whether a yes also counts for everything like this from now on.
    pub always: Option<bool>,
    /// Whether a yes also counts for the rest of what the nano was asked to do.
    pub for_request: Option<bool>,
    /// What they changed in the calls, if anything.
    #[serde(default)]
    pub edits: Vec<Change>,
    /// What they filled in where a server wants to know something. Empty if it only wants a yes.
    pub filled: Option<Vec<Entry>>,
}

#[laravel::input]
pub struct Entry {
    pub call: String,
    pub form: String,
    pub field: String,
    pub value: Option<String>,
}

#[laravel::input]
pub struct Change {
    pub call: String,
    pub field: String,
    pub text: Option<String>,
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    session: Session,
    nano: Nano,
    Valid(answer): Valid<Answer>,
) -> laravel::Result<Redirect> {
    let reply = match (answer.approve, answer.always.unwrap_or(false)) {
        (true, true) => runs::Answer::Always,
        (true, false) if answer.for_request.unwrap_or(false) => runs::Answer::ForRequest,
        (approve, _) => approve.into(),
    };

    let edits: Vec<_> = answer
        .edits
        .into_iter()
        .map(|change| Edit {
            call: change.call,
            field: change.field,
            text: change.text.unwrap_or_default(),
        })
        .collect();
    let filled: Option<Vec<_>> = answer.filled.map(|entries| {
        let filled = entries.into_iter().map(|entry| {
            let filled = Filled {
                form: entry.form,
                field: entry.field,
                value: entry.value.unwrap_or_default(),
            };

            (entry.call, filled)
        });

        filled.collect()
    });
    let person = Person::from(&user);
    // A yes lets a nano go ahead, and may do so from now on...
    let answered = Login::of(&session)
        .transaction(async || {
            let (message_id, calls) = (answer.message_id, &answer.calls);

            runs::record_filled(&nano, person, message_id, calls, reply, &edits, filled.as_deref()).await
        })
        .await?;

    if !answered {
        return Err(laravel::abort_with(409, "That request isn't waiting any more."));
    }

    runs::go_on(&nano, person, reply).await?;

    Ok(Redirect::back())
}
