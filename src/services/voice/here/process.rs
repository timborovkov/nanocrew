//! The process that writes down one recording. It starts with limits and none of Nanocrew's settings, because a
//! recording is a file from outside.

use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use rustix::process::{Resource, Rlimit, nice, setrlimit};
use serde::{Deserialize, Serialize};
use tinyasr::lid::{self, Mode};
use tinyasr::{DEFAULT_BEAM, Models, SAMPLE_RATE, Transcription};

use super::decode::{Unusable, decode};
use super::languages::{BUILT_IN, Language, Pack};

/// What the process is started with. It isn't for people, so no list of commands has it.
pub(super) const COMMAND: &str = "write-down-speech";

/// What it may use. Ten minutes take about a minute of one core, so this is for much slower ones.
const MAX_CPU_SECONDS: u64 = 600;
const MAX_MEMORY: u64 = 2 * 1024 * 1024 * 1024;

/// It lets everything else on the server go first.
const NICENESS: i32 = 10;

/// What comes with Nanocrew's image, next to the built-in pack.
const TELLS_LANGUAGES: &str = "tinylid.bin";
const FINDS_SPEECH: &str = "silero_vad.onnx";
const FINDS_PARAGRAPHS: &str = "tinypar.tpar";

/// The language that's taken when it isn't clear which one it is.
const USUAL: &str = "en";

/// What came of a recording.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Answer {
    Text(String),
    /// It's in a language that wasn't added, by tinylid's name for it.
    NotAdded(String),
    Unreadable,
    TooLong,
}

/// The file with a built-in or added pack.
pub(super) fn built_in_file(folder: &Path) -> PathBuf {
    folder.join(format!("{BUILT_IN}.tzf"))
}

/// Be that process, if that's what this was started for.
pub fn serve(arguments: &[OsString]) -> Option<ExitCode> {
    let (command, arguments) = arguments.split_first()?;

    (command == COMMAND).then(|| match answer(arguments) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    })
}

fn answer(arguments: &[OsString]) -> io::Result<()> {
    limit(Resource::Cpu, MAX_CPU_SECONDS)?;

    // macOS, where some of us work on this, refuses this one...
    if cfg!(target_os = "linux") {
        limit(Resource::As, MAX_MEMORY)?;
    }

    // It has nothing to save...
    limit(Resource::Fsize, 0)?;
    let _ = nice(NICENESS);

    let [folder, threads, max_seconds, added @ ..] = arguments else {
        return Err(io::Error::other("nothing to do"));
    };
    let folder = Path::new(folder);
    let mut packs = vec![(Pack::named(BUILT_IN).ok_or_else(broken)?, built_in_file(folder))];

    for pair in added.as_chunks::<2>().0 {
        let [name, file] = pair;
        let pack = name.to_str().and_then(Pack::named).ok_or_else(broken)?;

        packs.push((pack, PathBuf::from(file)));
    }

    let mut recording = Vec::new();
    io::stdin().lock().read_to_end(&mut recording)?;

    let answer = match decode(recording, number(max_seconds)?) {
        Ok(sound) => write_down(&sound, folder, &packs, number(threads)?)?,
        Err(Unusable::Unreadable) => Answer::Unreadable,
        Err(Unusable::TooLong) => Answer::TooLong,
    };

    io::stdout().lock().write_all(&serde_json::to_vec(&answer)?)
}

fn write_down(sound: &[f32], folder: &Path, packs: &[(&'static Pack, PathBuf)], threads: usize) -> io::Result<Answer> {
    let Some(heard) = tell(sound, folder, packs, threads)? else {
        return Ok(Answer::Text(String::new()));
    };
    let (pack, language) = match heard {
        Heard::Added(pack, language) => (pack, language),
        Heard::NotAdded(code) => return Ok(Answer::NotAdded(code)),
    };
    let file = packs
        .iter()
        .find_map(|(its, file)| (its.name == pack.name).then_some(file))
        .ok_or_else(broken)?;

    let mut models = Models::load_file(file, folder.join(FINDS_SPEECH)).map_err(io::Error::other)?;
    models
        .set_para_file(Some(&folder.join(FINDS_PARAGRAPHS)))
        .map_err(io::Error::other)?;
    models.set_threads(threads);

    let mut listener = Transcription::new(&models, language.in_pack, DEFAULT_BEAM).map_err(io::Error::other)?;
    let mut text = String::new();

    for second in sound.chunks(SAMPLE_RATE as usize) {
        listener.push(second);
        take(&mut listener, &mut text);
    }

    listener.finish();
    take(&mut listener, &mut text);

    Ok(Answer::Text(text))
}

fn take(listener: &mut Transcription<'_>, text: &mut String) {
    for words in listener.by_ref() {
        for word in words {
            if !word.join && !text.is_empty() {
                text.push(' ');
            }

            // A paragraph starts on a line of its own, and only an empty one between makes it look like it...
            text.push_str(&word.text.replace('\n', "\n\n"));
        }
    }
}

enum Heard {
    Added(&'static Pack, &'static Language),
    NotAdded(String),
}

/// Which language someone speaks, or nothing if nobody does.
fn tell(sound: &[f32], folder: &Path, packs: &[(&'static Pack, PathBuf)], threads: usize) -> io::Result<Option<Heard>> {
    let mut model = lid::Model::from_file(folder.join(TELLS_LANGUAGES)).map_err(io::Error::other)?;
    model
        .set_vad(&std::fs::read(folder.join(FINDS_SPEECH))?)
        .map_err(io::Error::other)?;
    model.set_threads(threads);

    // It only hears the first half a minute anyway...
    let start = &sound[..sound.len().min(90 * SAMPLE_RATE as usize)];
    let mut speech = model.speech(start).unwrap_or_default();

    // Someone may take their time before they begin...
    if speech.is_empty() && start.len() < sound.len() {
        speech = model.speech(sound).unwrap_or_default();
    }

    if speech.is_empty() {
        return Ok(None);
    }

    let added: Vec<&str> = packs
        .iter()
        .flat_map(|(pack, _)| pack.languages)
        .map(|language| language.code)
        .collect();
    let chances = model.predict_parallel(&speech, Mode::Fast);
    let among_added = model.restrict(&chances, &added);
    let first = |chances: &[f32]| model.top(chances, 1).first().copied();
    let seconds = speech.len() as f32 / SAMPLE_RATE as f32;

    Ok(Some(
        match choose(first(&chances), first(&among_added), seconds, &added) {
            Ok(code) => Pack::with(code)
                .map(|(pack, language)| Heard::Added(pack, language))
                .ok_or_else(broken)?,
            Err(code) => Heard::NotAdded(code.to_owned()),
        },
    ))
}

/// The added language to write down, or the one that it is instead. `likeliest` is out of all there are.
///
/// Measured on 594 pieces of English and 1,717 of German, French, Spanish and Russian, each 1 to 10 seconds long:
/// 590 of the English ones were taken for English. Others are named from about 2 seconds on. Before that, most
/// are too unclear, and only a clear one counts.
pub(super) fn choose<'a>(
    likeliest: Option<(&'a str, f32)>,
    likeliest_added: Option<(&'a str, f32)>,
    seconds: f32,
    added: &[&str],
) -> Result<&'a str, &'a str> {
    let is_long = seconds >= 5.0;
    let clear_enough = match seconds {
        ..2.0 => 0.9,
        2.0..5.0 => 0.8,
        _ => 0.7,
    };

    if let Some((code, chance)) = likeliest {
        if added.contains(&code) {
            if chance >= 0.6 {
                return Ok(code);
            }
        // That's what it says when it's none that it knows...
        } else if chance >= clear_enough && code != "other" {
            return Err(code);
        }
    }

    Ok(likeliest_added
        .filter(|(code, chance)| is_long && *chance >= 0.85 && added.contains(code))
        .map_or(USUAL, |(code, _)| code))
}

fn limit(resource: Resource, most: u64) -> io::Result<()> {
    let limit = Rlimit {
        current: Some(most),
        maximum: Some(most),
    };

    Ok(setrlimit(resource, limit)?)
}

fn number<T: std::str::FromStr>(argument: &OsString) -> io::Result<T> {
    argument
        .to_str()
        .and_then(|number| number.parse().ok())
        .ok_or_else(broken)
}

fn broken() -> io::Error {
    io::Error::other("that's not how this is started")
}

#[cfg(test)]
mod tests {
    use super::choose;

    const ADDED: &[&str] = &["en", "ru", "uk", "de"];

    #[test]
    fn takes_an_added_language_that_is_likely() {
        assert_eq!(choose(Some(("de", 0.6)), Some(("de", 0.9)), 1.0, ADDED), Ok("de"));
        // All there are leave it open, but among the added ones it's clear...
        assert_eq!(choose(Some(("de", 0.5)), Some(("de", 0.9)), 6.0, ADDED), Ok("de"));
        assert_eq!(choose(Some(("nl", 0.5)), Some(("de", 0.9)), 6.0, ADDED), Ok("de"));
    }

    #[test]
    fn names_one_that_was_not_added_only_if_it_is_clear() {
        for (seconds, clear, unclear) in [(1.0, 0.95, 0.85), (3.0, 0.85, 0.75), (8.0, 0.75, 0.65)] {
            assert_eq!(choose(Some(("fr", clear)), None, seconds, ADDED), Err("fr"));
            assert_eq!(choose(Some(("fr", unclear)), None, seconds, ADDED), Ok("en"));
        }
    }

    #[test]
    fn takes_it_for_english_when_it_cannot_tell() {
        assert_eq!(choose(None, None, 9.0, ADDED), Ok("en"));
        assert_eq!(choose(Some(("other", 0.99)), Some(("ru", 0.5)), 9.0, ADDED), Ok("en"));
        // It's too short to go by the added ones alone...
        assert_eq!(choose(Some(("nl", 0.5)), Some(("de", 0.9)), 2.0, ADDED), Ok("en"));
    }
}
