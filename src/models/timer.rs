use laravel::ai;
use laravel::db;
use laravel::time::tz::TimeZone;
use laravel::time::{SignedDuration, Timestamp};
use serde::de::Error;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};

use super::{Kind, MIN_MINUTES, Schedule, When};

/// How many schedules one routine can have.
pub const MAX_TIMERS: usize = 5;

/// The least time between two runs, also when they're from two schedules.
const GAP: SignedDuration = SignedDuration::from_mins(MIN_MINUTES as i64);

/// One of a routine's schedules.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Timer {
    pub schedule: Schedule,
    /// When it's due next. Each has its own, because an interval counts from its last time.
    pub next: Option<Timestamp>,
}

/// All of a routine's schedules. Without any, only its owner or an event starts it.
///
/// Their times only count while the routine has a `next_run_at`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, db::Json)]
pub struct Timers(pub Vec<Timer>);

impl Timers {
    pub fn iter(&self) -> impl Iterator<Item = &Timer> {
        self.0.iter()
    }

    /// The first time any of them is due.
    pub fn first(&self) -> Option<Timestamp> {
        self.iter().filter_map(|timer| timer.next).min()
    }

    /// The way they were written down, to read or change.
    pub fn written(&self, zone: &TimeZone) -> Vec<When> {
        self.iter().map(|timer| timer.schedule.written(zone)).collect()
    }

    /// Whether there's nothing but times that have passed.
    pub fn are_over(&self, now: Timestamp) -> bool {
        !self.0.is_empty() && self.iter().all(|timer| timer.schedule.is_over(now))
    }

    /// Whether a reminder is due, which has no other time.
    pub fn have_reminder_due(&self, now: Timestamp) -> bool {
        self.iter()
            .any(|timer| timer.schedule.is_once() && timer.next.is_some_and(|next| next <= now))
    }

    /// The time of a reminder in here that has come, and that isn't in the new ones.
    pub fn lost_reminder(&self, new: &Self, now: Timestamp) -> Option<Timestamp> {
        self.iter()
            .filter(|old| !new.iter().any(|timer| timer.schedule == old.schedule))
            .filter_map(|old| match old.schedule {
                Schedule::Once { at } if at <= now => Some(at),
                _ => None,
            })
            .min()
    }

    pub fn forget_times(&mut self) {
        for timer in &mut self.0 {
            timer.next = None;
        }
    }

    /// Plan them all from now.
    pub fn plan(&mut self, zone: &TimeZone, now: Timestamp) -> Option<Timestamp> {
        self.forget_times();

        for timer in &mut self.0 {
            timer.next = timer.schedule.next(None, zone, now);
        }

        self.tidy(now);
        self.first()
    }

    /// Plan those with a time of day again, for a clock in another place.
    pub fn follow(&mut self, zone: &TimeZone, now: Timestamp) -> Option<Timestamp> {
        for timer in self.0.iter_mut().filter(|timer| timer.schedule.follows_the_clock()) {
            timer.next = timer.schedule.next(None, zone, now);
        }

        self.first()
    }

    /// Move on everything that was due by now, because one run counts for all of it. `due` is when
    /// the routine was, and what comes sooner after that than any routine may run waits until then.
    pub fn advance(&mut self, due: Option<Timestamp>, zone: &TimeZone, now: Timestamp) -> Option<Timestamp> {
        for timer in &mut self.0 {
            if timer.next.is_some_and(|next| next <= now) {
                timer.next = timer.schedule.next(timer.next, zone, now);
            }
        }

        self.tidy(now);

        let next = self.first()?;

        Some(due.map_or(next, |due| next.max(due + GAP)))
    }

    /// Keep one of each, and drop times that have passed. One stays if it's all there is, so the
    /// routine shows when it was.
    pub fn tidy(&mut self, now: Timestamp) {
        let mut seen: Vec<Schedule> = Vec::new();
        self.0.retain(|timer| {
            let is_new = !seen.contains(&timer.schedule);
            seen.push(timer.schedule.clone());

            is_new
        });

        if self.are_over(now) {
            self.0.truncate(1);
        } else {
            self.0
                .retain(|timer| timer.next.is_some() || !timer.schedule.is_over(now));
        }
    }
}

/// Schedules as a form or a nano writes them down: a list, or only one.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Whens(Vec<When>);

impl Whens {
    /// Those that say a time.
    pub fn each(&self) -> impl Iterator<Item = &When> {
        self.0.iter().filter(|when| when.kind != Kind::Manual)
    }
}

impl From<Vec<When>> for Whens {
    fn from(whens: Vec<When>) -> Self {
        Self(whens)
    }
}

impl From<&When> for Whens {
    fn from(when: &When) -> Self {
        Self(vec![when.clone()])
    }
}

/// Models and older pages send one without a list around it.
impl<'de> Deserialize<'de> for Whens {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let written = match Value::deserialize(deserializer)? {
            Value::Array(whens) => whens,
            when => vec![when],
        };

        written
            .into_iter()
            .map(serde_json::from_value)
            .collect::<Result<_, _>>()
            .map(Self)
            .map_err(D::Error::custom)
    }
}

impl ai::Schema for Whens {
    fn schema() -> Value {
        json!({ "type": "array", "items": When::schema(), "maxItems": MAX_TIMERS })
    }
}

#[cfg(test)]
mod tests {
    use laravel::time::civil::time;

    use super::*;

    fn at(time: &str) -> Timestamp {
        time.parse().expect("a time")
    }

    fn timers(schedules: impl IntoIterator<Item = Schedule>) -> Timers {
        let timer = |schedule| Timer { schedule, next: None };

        Timers(schedules.into_iter().map(timer).collect())
    }

    #[test]
    fn times_that_fall_together_count_once() {
        let zone = TimeZone::get("Europe/Copenhagen").expect("a timezone");
        // On this night the clock goes from 02:00 to 03:00, so both show 03:15...
        let mut timers = timers([
            Schedule::Daily {
                time: time(2, 15, 0, 0),
            },
            Schedule::Daily {
                time: time(3, 15, 0, 0),
            },
        ]);
        let due = at("2027-03-28T01:15:00Z");

        assert_eq!(timers.plan(&zone, at("2027-03-27T12:00:00Z")), Some(due));
        assert_eq!(timers.advance(Some(due), &zone, due), Some(at("2027-03-29T00:15:00Z")));
        let due = at("2027-03-29T00:15:00Z");
        assert_eq!(timers.advance(Some(due), &zone, due), Some(at("2027-03-29T01:15:00Z")));
    }

    #[test]
    fn an_interval_keeps_its_own_count_and_a_close_time_waits() {
        let zone = TimeZone::UTC;
        let start = at("2027-01-08T08:00:00Z");
        let mut timers = timers([Schedule::Interval { minutes: 90 }, Schedule::Hourly { minute: 28 }]);

        let due = timers.plan(&zone, start);
        assert_eq!(due, Some(at("2027-01-08T08:28:00Z")));
        // 09:28, then 09:30, which is too soon after that...
        let due = timers.advance(due, &zone, at("2027-01-08T08:28:05Z"));
        assert_eq!(due, Some(at("2027-01-08T09:28:00Z")));
        let due = timers.advance(due, &zone, at("2027-01-08T09:28:05Z"));
        assert_eq!(due, Some(at("2027-01-08T09:33:00Z")));
        let due = timers.advance(due, &zone, at("2027-01-08T09:33:05Z"));
        assert_eq!(due, Some(at("2027-01-08T10:28:00Z")));
        assert_eq!(timers.0[0].next, Some(at("2027-01-08T11:00:00Z")));
    }

    #[test]
    fn a_time_that_passed_goes_unless_it_is_all_there_is() {
        let now = at("2027-01-08T08:00:00Z");
        let once = Schedule::Once {
            at: at("2027-01-08T07:00:00Z"),
        };

        let mut alone = timers([once.clone()]);
        alone.tidy(now);
        assert_eq!(alone.0.len(), 1);
        assert!(alone.are_over(now) && !Timers::default().are_over(now));

        let mut beside = timers([once, Schedule::Hourly { minute: 0 }]);
        beside.tidy(now);
        assert_eq!(beside.0.len(), 1);
        assert!(!beside.are_over(now));
    }
}
