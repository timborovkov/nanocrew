use std::collections::BTreeMap;

use laravel::db::Json;
use laravel::model::model;
use laravel::prelude::*;
use laravel::time::Timestamp;
use laravel::time::tz::TimeZone;
use serde::{Deserialize, Serialize};

use super::schedule::{BadSchedule, Kind, When};

/// When this install backs itself up. There's one at most, and none until someone saves it.
#[model]
pub struct BackupSchedule {
    pub id: u64,
    pub enabled: bool,
    /// The days of the week, from 1 for Monday to 7 for Sunday. All of them is every day.
    pub days: Json<Vec<i8>>,
    /// On the clock of whoever runs the install, like 03:00.
    pub time: String,
    /// How many automatic backups stay.
    pub keep: u32,
    /// When the next one is due. Empty while it's off, and after a restore until the server has planned again.
    pub next_run_at: Option<Timestamp>,
    /// Whether someone was told that automatic backups fail, so they hear it once until one works again.
    #[default]
    pub told: bool,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl BackupSchedule {
    /// The first time after `now` on any of these days, or what's wrong with them.
    pub fn next(days: &[i8], time: &str, zone: &TimeZone, now: Timestamp) -> Result<Option<Timestamp>, BadSchedule> {
        let mut first = None;

        for weekday in days {
            let when = When {
                kind: Kind::Weekly,
                weekday: Some(*weekday),
                time: Some(time.to_owned()),
                ..When::default()
            };
            let next = when.read(zone, now)?.next(None, zone, now);
            first = first.into_iter().chain(next).min();
        }

        Ok(first)
    }

    pub fn next_after(&self, zone: &TimeZone, now: Timestamp) -> Option<Timestamp> {
        Self::next(&self.days.0, &self.time, zone, now).ok().flatten()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum BackupStatus {
    /// Also what's left of one when the server was stopped.
    Running,
    Done,
    Failed,
}

/// Which files of a nano are in a backup.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NanoFiles {
    /// When they got their place on this machine.
    pub made_at: String,
    /// Which `Computer` they were on, by its number and when it was written down. After a reset it's another
    /// one, and a restore forgets it. So with the same one, files from another time are there because the old
    /// ones were lost.
    pub computer: Option<String>,
}

impl NanoFiles {
    pub fn is_on(&self, computer: &str) -> bool {
        self.computer.as_deref() == Some(computer)
    }
}

/// A backup the server made, or tried to. What the command makes isn't here.
#[model]
pub struct BackupRun {
    pub id: u64,
    /// Whether the schedule started it. Only those are ever deleted by themselves.
    pub automatic: bool,
    pub status: BackupStatus,
    pub attempts: u32,
    /// Its name in the folder, once it's there.
    pub file: Option<String>,
    pub bytes: Option<u64>,
    /// Of the whole file. The three of these are saved just before it gets its name.
    pub checksum: Option<String>,
    /// The nanos whose files are in it.
    #[default]
    pub nanos: Json<BTreeMap<String, NanoFiles>>,
    /// Those whose files were gone, though nobody asked for that, each with its computer. They can have new
    /// ones in it.
    #[default]
    pub lost: Json<BTreeMap<String, String>>,
    /// Why it failed.
    pub problem: Option<String>,
    /// What isn't in it that someone may expect.
    pub notes: Json<Vec<String>>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn next(days: &[i8], time: &str, now: &str) -> Option<String> {
        let zone = TimeZone::get("Europe/Copenhagen").expect("a timezone");
        let now = now.parse().expect("a time");

        BackupSchedule::next(days, time, &zone, now)
            .expect("a schedule")
            .map(|at| at.to_string())
    }

    #[test]
    fn the_first_of_the_chosen_days_counts() {
        // A Wednesday...
        let now = "2026-12-30T12:00:00Z";

        assert_eq!(next(&[1, 4, 6], "03:00", now).as_deref(), Some("2026-12-31T02:00:00Z"));
        assert_eq!(next(&[1, 3], "03:00", now).as_deref(), Some("2027-01-04T02:00:00Z"));
        assert_eq!(next(&[3], "14:00", now).as_deref(), Some("2026-12-30T13:00:00Z"));
        assert_eq!(next(&[], "03:00", now), None);
    }

    #[test]
    fn a_day_the_clock_changes_has_one_too() {
        let every_day = [1, 2, 3, 4, 5, 6, 7];

        // 02:30 doesn't exist on 28 March, and comes twice on 31 October...
        assert_eq!(
            next(&every_day, "02:30", "2027-03-27T12:00:00Z").as_deref(),
            Some("2027-03-28T01:30:00Z")
        );
        assert_eq!(
            next(&every_day, "02:30", "2027-10-31T00:30:00Z").as_deref(),
            Some("2027-11-01T01:30:00Z")
        );
    }
}
