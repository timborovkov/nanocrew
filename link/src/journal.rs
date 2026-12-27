//! Every command that began here, and how it ended. It's written down before a command starts, so none ever runs
//! twice, and its owner can read it.

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::protocol::{Start, State};

/// Once it's larger, the older half goes.
const MOST_BYTES: u64 = 10 * 1024 * 1024;

pub struct Journal {
    file: File,
    /// Without how it ended, for one that began.
    known: HashMap<String, Option<State>>,
}

#[derive(Serialize, Deserialize)]
struct Line {
    time: String,
    number: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    nano: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    folder: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    over: Option<State>,
}

impl Journal {
    pub fn open(path: &Path) -> io::Result<Self> {
        shorten(path)?;

        let text = match fs::read(path) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(error),
        };
        let mut known = HashMap::new();

        // The last line may have been cut off...
        for line in String::from_utf8_lossy(&text).lines() {
            if let Ok(line) = serde_json::from_str::<Line>(line) {
                known.insert(line.number, line.over);
            }
        }

        let mut file = OpenOptions::new().create(true).append(true).mode(0o600).open(path)?;

        if text.last().is_some_and(|last| *last != b'\n') {
            file.write_all(b"\n")?;
        }

        Ok(Self { file, known })
    }

    /// Write down that a command is about to begin. Only once this is saved may it.
    pub fn begins(&mut self, start: &Start) -> io::Result<()> {
        self.write(&Line {
            time: now(),
            number: start.number.clone(),
            nano: Some(start.nano.clone()),
            folder: start.folder.clone(),
            command: Some(start.command.clone()),
            over: None,
        })?;
        self.known.insert(start.number.clone(), None);

        Ok(())
    }

    pub fn is_over(&mut self, number: &str, state: &State) -> io::Result<()> {
        self.known.insert(number.to_owned(), Some(state.clone()));

        self.write(&Line {
            time: now(),
            number: number.to_owned(),
            nano: None,
            folder: None,
            command: None,
            over: Some(state.clone()),
        })
    }

    pub fn knows(&self, number: &str) -> bool {
        self.known.contains_key(number)
    }

    /// What became of a command that doesn't run now.
    pub fn became_of(&self, number: &str) -> State {
        match self.known.get(number) {
            Some(Some(state)) => state.clone(),
            Some(None) => State::Lost,
            None => State::Never,
        }
    }

    fn write(&mut self, line: &Line) -> io::Result<()> {
        let mut text = serde_json::to_vec(line)?;
        text.push(b'\n');
        self.file.write_all(&text)?;

        self.file.sync_data()
    }
}

fn shorten(path: &Path) -> io::Result<()> {
    let size = match fs::metadata(path) {
        Ok(about) => about.len(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };

    if size <= MOST_BYTES {
        return Ok(());
    }

    let text = fs::read(path)?;
    let half = &text[text.len() / 2..];
    let from = half.iter().position(|byte| *byte == b'\n').map_or(0, |at| at + 1);
    let new = path.with_extension("new");
    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .mode(0o600)
        .open(&new)?;
    file.write_all(&half[from..])?;
    file.sync_all()?;

    fs::rename(new, path)
}

fn now() -> String {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());

    in_words(seconds)
}

/// A time in UTC, such as `2026-12-27T14:10:00Z`.
fn in_words(seconds: u64) -> String {
    let (day, rest) = (seconds / 86_400, seconds % 86_400);
    // Years that start in March have their leap day at the end, and 400 of them always have as many days...
    let from_march = day + 719_468;
    let (era, of_era) = (from_march / 146_097, from_march % 146_097);
    let year_of_era = (of_era - of_era / 1_460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * of_year + 2) / 153;
    let date = of_year - (153 * month_from_march + 2) / 5 + 1;
    let month = if month_from_march < 10 {
        month_from_march + 3
    } else {
        month_from_march - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);

    format!(
        "{year:04}-{month:02}-{date:02}T{:02}:{:02}:{:02}Z",
        rest / 3_600,
        rest / 60 % 60,
        rest % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_right_around_leap_days() {
        for (seconds, words) in [
            (0, "1970-01-01T00:00:00Z"),
            (951_782_400, "2000-02-29T00:00:00Z"),
            (951_868_800, "2000-03-01T00:00:00Z"),
            (1_798_380_600, "2026-12-27T14:10:00Z"),
            (4_102_444_799, "2099-12-31T23:59:59Z"),
        ] {
            assert_eq!(in_words(seconds), words);
        }
    }
}
