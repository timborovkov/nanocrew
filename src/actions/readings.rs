//! Reading what nanos wrote aloud: with which voice, who gets the text for it, and what it costs.

use std::sync::Arc;
use std::time::{Duration, Instant};

use laravel::container::singleton;
use laravel::model::{create, update};
use laravel::task;
use serde::Serialize;

use super::devices::{self, Login};
use super::nano_choices;
use super::spending;
use super::voice::{self, VoiceModel};
use crate::models::{Nano, Person, Purpose, Speaks, UsageRecord, User};
use crate::services::providers::KeyTrouble;
use crate::services::voice::readings::{Next, Reading, Readings, Sound};
use crate::services::voice::{Failure, Part, Turn, prose, speak};

/// What a voice of the device is saved with, in place of a model.
const DEVICE: &str = "device";

const SAMPLE: &str = "Hello! This is how I sound when I read an answer to you. Shall we begin?";

/// How long to wait before asking OpenRouter each time what something cost. It takes a few seconds to know.
const ASK_FOR_COST: [Duration; 4] = [
    Duration::ZERO,
    Duration::from_secs(3),
    Duration::from_secs(10),
    Duration::from_secs(30),
];

/// Who reads it. Looked up again for each piece, because they may have changed it by then.
pub struct Voice {
    /// A [`VoiceModel::id`].
    model: String,
    name: Option<String>,
}

/// What a browser needs to play it.
#[derive(Debug, Serialize)]
#[serde(untagged)]
pub enum Started {
    /// It has to read this itself.
    Device { texts: Vec<String>, voice: Option<String> },
    /// The server has the sound, in this many pieces.
    Model { id: String, pieces: usize },
}

/// Why nothing is read.
pub enum Unread {
    /// They don't know yet that this is who gets the text.
    Moved(Box<VoiceModel>),
    /// Trying again won't help before they changed something.
    NotSetUp(&'static str),
    /// It has no words, only code or a picture.
    Empty,
}

/// Which voice someone wants to hear.
pub enum Wanted<'a> {
    /// The one that this nano has for them.
    Of(&'a Nano),
    /// This one of the model that speaks now, or its usual one.
    Named(Option<String>),
}

/// Read what a nano wrote. `told` is where they just read that the text goes, if they didn't know before.
pub async fn start(
    user: &User,
    login: &Login,
    text: &str,
    wanted: Wanted<'_>,
    told: Option<&str>,
) -> laravel::Result<Result<Started, Unread>> {
    let texts = prose::pieces(text);

    if texts.is_empty() {
        return Ok(Err(Unread::Empty));
    }

    let choice = voice::saved(user.id).await?;
    let choice = choice.as_ref();

    if choice.is_some_and(|choice| choice.speaks == Speaks::Off) {
        return Ok(Err(Unread::NotSetUp(
            "Reading aloud is off. Turn it on in Settings, under Voice.",
        )));
    }

    if choice.and_then(|choice| voice::gone(Part::Speak, choice)).is_some() {
        return Ok(Err(Unread::NotSetUp(
            "The model you picked for reading aloud is gone. Pick another one in Settings, under Voice.",
        )));
    }

    // A voice only counts for the model that has it...
    let of_nano = match &wanted {
        Wanted::Of(nano) => {
            let choice = nano_choices::of(nano, user).await?;

            choice.voice_model.zip(choice.voice)
        }
        Wanted::Named(_) => None,
    };
    let own = |model: &str| of_nano.clone().filter(|(its, _)| its == model).map(|(_, voice)| voice);

    let Some(speaker) = voice::model_for(Part::Speak, user, choice).await? else {
        return Ok(Ok(Started::Device {
            voice: own(DEVICE).or_else(|| choice?.device_voice.clone()),
            texts,
        }));
    };

    if !voice::agreed(Part::Speak, user, login, &speaker, told).await? {
        return Ok(Err(Unread::Moved(Box::new(speaker))));
    }

    let named = match wanted {
        Wanted::Named(named) => named,
        Wanted::Of(_) => own(&speaker.model).or_else(|| voice::picked_voice(choice, &speaker)),
    };
    let name = match named.or_else(|| speaker.usual_voice().map(str::to_owned)) {
        Some(name) => Some(name),
        None => speak::voices(speaker.provider, &speaker.model).await.into_iter().next(),
    };

    let pieces = texts.len();
    let voice = Voice {
        model: speaker.id,
        name,
    };
    let id = laravel::resolve::<Readings<Voice>>()
        .await?
        .open(Reading::new(user.id, voice, texts));

    Ok(Ok(Started::Model { id, pieces }))
}

/// Let someone hear a voice of the model that speaks now.
pub async fn sample(
    user: &User,
    login: &Login,
    voice: Option<String>,
    told: Option<&str>,
) -> laravel::Result<Result<Started, Unread>> {
    start(user, login, SAMPLE, Wanted::Named(voice), told).await
}

/// The sound of one piece, which may still be on its way. The one after it is made too, so there's no
/// silence between them. Nothing if it isn't theirs, or it's gone.
pub async fn piece(user: &User, login: &Login, id: &str, index: usize) -> laravel::Result<Option<Arc<Sound>>> {
    let readings = laravel::resolve::<Readings<Voice>>().await?;
    let Some(reading) = readings.find(user.id, id) else {
        return Ok(None);
    };
    let sound = match reading.piece(index) {
        Some(Next::Known(sound)) => sound,
        Some(Next::New(text, sound)) => {
            match readings.turn(user.id) {
                Some(turn) => make(user.clone(), login, reading.clone(), text, sound.clone(), turn),
                None => sound.finish(Err("Too much is being read to you at once. Try again in a moment."
                    .to_owned()
                    .into())),
            }

            sound
        }
        None => return Ok(None),
    };

    reading.is_at(index);

    if index + 1 < reading.count()
        && let Some(turn) = readings.turn(user.id)
        && let Some(Next::New(text, sound)) = reading.piece(index + 1)
    {
        make(user.clone(), login, reading, text, sound, turn);
    }

    Ok(Some(sound))
}

pub async fn stop(user: &User, id: &str) -> laravel::Result<()> {
    laravel::resolve::<Readings<Voice>>().await?.close(user.id, id);

    Ok(())
}

/// Have a piece read. Its own task, because closing the page wouldn't take back what the provider charges
/// for. It stops when their login ends.
fn make(user: User, login: &Login, reading: Arc<Reading<Voice>>, text: String, sound: Arc<Sound>, turn: Turn) {
    let logged_out = devices::until_logged_out(Person::from(&user), login.device_id());

    task::spawn(async move {
        let read = tokio::select! {
            read = read(&user, &reading.voice, &text, &sound) => read,
            ended = logged_out => ended.map(|()| (Err("You were signed out.".to_owned().into()), None)),
        };
        drop(turn);

        let (end, cost) = read.unwrap_or_else(|error| {
            laravel::report(error);

            (Err("That didn't work. Try again.".to_owned().into()), None)
        });
        sound.finish(end);

        if let Some(cost) = cost
            && let Err(error) = cost.look_up().await
        {
            laravel::report(error);
        }
    });
}

/// What something cost, which OpenRouter only knows later.
struct Later {
    record: UsageRecord,
    access: crate::services::providers::Access,
    base: String,
    receipt: String,
}

/// How it ended, and what to ask about its cost. What broke off can cost too.
async fn read(
    user: &User,
    voice: &Voice,
    text: &str,
    sound: &Sound,
) -> laravel::Result<(Result<(), Failure>, Option<Later>)> {
    let choice = voice::saved(user.id).await?;
    let speaker = voice::model_for(Part::Speak, user, choice.as_ref()).await?;
    let Some(speaker) = speaker.filter(|speaker| speaker.id == voice.model) else {
        return Ok((
            Err("What reads aloud was changed. Play it again.".to_owned().into()),
            None,
        ));
    };

    if let Some(hold) = spending::before_asking(user.into(), None, Some(speaker.provider)).await? {
        let failure = Failure {
            reason: hold.reason().into_owned(),
            in_settings: true,
            key_trouble: KeyTrouble::None,
        };

        return Ok((Err(failure), None));
    }

    let (access, base) = match speaker.access().await? {
        Ok(access) => access,
        Err(reason) => {
            let failure = Failure {
                reason,
                in_settings: true,
                key_trouble: KeyTrouble::None,
            };

            return Ok((Err(failure), None));
        }
    };

    let started = Instant::now();
    let spoken = speak::speak(&access, &base, &speaker.model, voice.name.as_deref(), text, sound).await;
    tracing::debug!(
        model = %speaker.model,
        worked = spoken.as_ref().is_ok_and(|spoken| spoken.end.is_ok()),
        first_sound_ms = spoken.as_ref().ok().and_then(|spoken| spoken.first_sound).map(|first| first.as_millis()),
        took_ms = started.elapsed().as_millis(),
        "read aloud"
    );

    speaker.look_at(&spoken).await;

    let spoken = match spoken {
        Ok(spoken) => spoken,
        Err(failure) => return Ok((Err(failure), None)),
    };

    let record = create!(UsageRecord {
        user_id: user.id,
        nano_id: None::<u64>,
        nano_name: "",
        connection_id: speaker.connection_id,
        provider: Some(speaker.provider),
        model: speaker.model.clone(),
        asked_model: speaker.model,
        purpose: Purpose::Speak,
        input_tokens: 0_u64,
        cached_tokens: 0_u64,
        cache_write_tokens: 0_u64,
        output_tokens: 0_u64,
        seconds: None::<u32>,
        characters: Some(spoken.characters),
        cost: spoken.cost,
        // The price list only knows tokens...
        price_after: None::<laravel::time::Timestamp>,
    })
    .await?;

    let later = spoken.receipt.map(|receipt| Later {
        record,
        access,
        base,
        receipt,
    });

    Ok((spoken.end, later))
}

impl Later {
    async fn look_up(mut self) -> laravel::Result<()> {
        for wait in ASK_FOR_COST {
            tokio::time::sleep(wait).await;

            if let Some(cost) = speak::cost(&self.access, &self.base, &self.receipt).await {
                let record = &mut self.record;

                return update!(record { cost: Some(cost) }).await;
            }
        }

        Ok(())
    }
}

#[singleton]
async fn readings() -> laravel::Result<Readings<Voice>> {
    Ok(Readings::default())
}
