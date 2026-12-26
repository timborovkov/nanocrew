//! What was said in someone's meetings and phone calls, for their nano to read again. It's only for them, so
//! it never goes to the nano's computer, where everyone in the space can look.

use serde_json::{Value, json};

use crate::actions::uploads;
use crate::models::{Nano, Person, Run, Trigger, Upload};

/// How many are listed.
const LISTED: usize = 50;
/// How much of one is read at once.
const PART_CHARS: usize = 30_000;

/// All that this nano heard for this person, newest first.
async fn of(nano: &Nano, person: Person) -> laravel::Result<Vec<Upload>> {
    let runs = Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .filter(Run::user_id.eq(person.id()))
        .filter(Run::trigger.is_in(Trigger::PRIVATE))
        .pluck(Run::id)
        .await?;

    Upload::query()
        .filter(Upload::run_id.is_in(runs))
        .order_by(Upload::id.desc())
        .get()
        .await
}

pub async fn is_any(nano: &Nano, person: Person) -> laravel::Result<bool> {
    Ok(!of(nano, person).await?.is_empty())
}

pub async fn list(nano: &Nano, person: Person) -> laravel::Result<Value> {
    let all = of(nano, person).await?;
    let listed = all.iter().take(LISTED);
    let listed: Vec<_> = listed.map(|file| json!({ "id": file.id, "name": file.name })).collect();

    Ok(json!({ "transcripts": listed, "older_left_out": all.len() - listed.len() }))
}

/// Part of one, from this character on.
pub async fn read(nano: &Nano, person: Person, id: u64, from: usize) -> laravel::Result<Value> {
    let Some(file) = of(nano, person).await?.into_iter().find(|file| file.id == id) else {
        return Err(laravel::abort_with(
            404,
            "Your owner has no transcript with that id. Leave the id out to see which there are.",
        ));
    };
    let text = uploads::read(&(&file).into()).await?;
    let text = String::from_utf8_lossy(&text);
    let part: String = text.chars().skip(from).take(PART_CHARS).collect();
    let next = from + part.chars().count();

    Ok(json!({
        "name": file.name,
        "text": part,
        "next": (next < text.chars().count()).then_some(next),
    }))
}
