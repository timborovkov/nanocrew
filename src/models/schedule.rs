// Adapted from Rakazo (https://github.com/elie222/rakazo), Apache-2.0. Changed for Nanocrew.
use cronexpr::{Crontab, MakeTimestamp};
use laravel::ai;
use laravel::db;
use laravel::prelude::*;
use laravel::time::civil::{Date, DateTime, Time, Weekday};
use laravel::time::tz::TimeZone;
use laravel::time::{Timestamp, ToSpan};
use laravel::validation::Validate;
use serde::{Deserialize, Serialize};

/// The shortest time between two runs, however a schedule is written.
pub const MIN_MINUTES: u32 = 5;
const MAX_MINUTES: u32 = 60 * 24 * 365;

/// When a routine runs. Times of day are its owner's, wherever that is by then.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, db::Json)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Schedule {
    /// Only when its owner or a webhook starts it.
    Manual,
    Hourly {
        minute: i8,
    },
    Daily {
        time: Time,
    },
    Weekdays {
        time: Time,
    },
    /// Days count from Monday, which is 1.
    Weekly {
        weekday: i8,
        time: Time,
    },
    /// A day the month doesn't have means its last one.
    Monthly {
        day: i8,
        time: Time,
    },
    Interval {
        minutes: u32,
    },
    Cron {
        expression: String,
    },
    Once {
        at: Timestamp,
    },
}

/// How often a routine runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum, ai::Schema)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Never by itself.
    #[default]
    Manual,
    /// Every hour, at `minute`.
    Hourly,
    /// Every day, at `time`.
    Daily,
    /// Monday to Friday, at `time`.
    Weekdays,
    /// Every week, on `weekday` at `time`.
    Weekly,
    /// Every month, on `day` at `time`.
    Monthly,
    /// Every so many `minutes`.
    Interval,
    /// A `cron` expression, for anything the others can't say.
    Cron,
    /// One time only, `at` a set time or `in_minutes`.
    Once,
}

/// A schedule as a form or a nano writes it down. All times are the owner's local time.
#[derive(Clone, Debug, Default, Serialize, Deserialize, Validate, ai::Schema)]
pub struct When {
    pub kind: Kind,
    /// The minute of the hour, from 0 to 59.
    pub minute: Option<i8>,
    /// The time of day, on a 24-hour clock, like 08:30.
    pub time: Option<String>,
    /// The day of the week, from 1 for Monday to 7 for Sunday.
    pub weekday: Option<i8>,
    /// The day of the month, from 1 to 31.
    pub day: Option<i8>,
    /// How many minutes apart, 5 or more.
    pub minutes: Option<u32>,
    /// Five fields: minute, hour, day of the month, month, day of the week.
    pub cron: Option<String>,
    /// A date and time, like 2030-01-31T09:00.
    pub at: Option<String>,
    /// How many minutes from now.
    pub in_minutes: Option<u32>,
}

/// Why a schedule can't be used, and which field to fix.
#[derive(Debug, PartialEq, Eq)]
pub struct BadSchedule {
    pub field: &'static str,
    pub message: &'static str,
}

impl When {
    pub fn read(&self, zone: &TimeZone, now: Timestamp) -> Result<Schedule, BadSchedule> {
        Ok(match self.kind {
            Kind::Manual => Schedule::Manual,
            Kind::Hourly => Schedule::Hourly {
                minute: within(self.minute, 0, 59, "minute", "Choose a minute from 0 to 59.")?,
            },
            Kind::Daily => Schedule::Daily {
                time: self.read_time()?,
            },
            Kind::Weekdays => Schedule::Weekdays {
                time: self.read_time()?,
            },
            Kind::Weekly => Schedule::Weekly {
                weekday: within(self.weekday, 1, 7, "weekday", "Choose a day of the week.")?,
                time: self.read_time()?,
            },
            Kind::Monthly => Schedule::Monthly {
                day: within(self.day, 1, 31, "day", "Choose a day from 1 to 31.")?,
                time: self.read_time()?,
            },
            Kind::Interval => Schedule::Interval {
                minutes: self
                    .minutes
                    .filter(|minutes| (MIN_MINUTES..=MAX_MINUTES).contains(minutes))
                    .ok_or_else(|| bad("minutes", "Choose 5 minutes or more, up to a year."))?,
            },
            Kind::Cron => Schedule::Cron {
                expression: read_cron(self.cron.as_deref().unwrap_or_default(), zone, now)?,
            },
            Kind::Once => Schedule::Once {
                at: self.read_moment(zone, now)?,
            },
        })
    }

    fn read_time(&self) -> Result<Time, BadSchedule> {
        self.time
            .as_deref()
            .and_then(|time| Time::strptime("%H:%M", time.trim()).ok())
            .ok_or_else(|| bad("time", "Choose a time, like 08:30."))
    }

    fn read_moment(&self, zone: &TimeZone, now: Timestamp) -> Result<Timestamp, BadSchedule> {
        if let Some(minutes) = self.in_minutes {
            return (1..=MAX_MINUTES)
                .contains(&minutes)
                .then(|| now + i64::from(minutes).minutes())
                .ok_or_else(|| bad("in_minutes", "Choose between 1 minute and a year from now."));
        }

        let at = self
            .at
            .as_deref()
            .and_then(|at| DateTime::strptime("%Y-%m-%dT%H:%M", at.trim()).ok())
            .and_then(|at| place(at, zone))
            .ok_or_else(|| bad("at", "Choose a date and time."))?;

        if at <= now {
            return Err(bad("at", "Choose a time that hasn't passed yet."));
        }

        Ok(at)
    }
}

impl Schedule {
    /// The first time after `now`. `last` is when it was due before, which intervals count from.
    pub fn next(&self, last: Option<Timestamp>, zone: &TimeZone, now: Timestamp) -> Option<Timestamp> {
        match self {
            Self::Manual => None,
            Self::Hourly { minute } => next_hour(*minute, zone, now),
            Self::Daily { time } => next_day(*time, zone, now, |_| true),
            Self::Weekdays { time } => next_day(*time, zone, now, |date| {
                !matches!(date.weekday(), Weekday::Saturday | Weekday::Sunday)
            }),
            Self::Weekly { weekday, time } => next_day(*time, zone, now, |date| {
                date.weekday().to_monday_one_offset() == *weekday
            }),
            Self::Monthly { day, time } => {
                next_day(*time, zone, now, |date| date.day() == (*day).min(date.days_in_month()))
            }
            Self::Interval { minutes } => {
                let step = i64::from(*minutes) * 60;
                let start = last.unwrap_or(now).as_second();
                let steps = (now.as_second() - start).div_euclid(step) + 1;

                Timestamp::from_second(start + steps.max(1) * step).ok()
            }
            Self::Cron { expression } => next_cron(expression, zone, now),
            Self::Once { at } => (*at > now).then_some(*at),
        }
    }

    /// The schedule the way it was written down, to read or change.
    pub fn written(&self, zone: &TimeZone) -> When {
        let clock = |time: &Time| Some(time.strftime("%H:%M").to_string());
        let mut when = When::default();

        when.kind = match self {
            Self::Manual => Kind::Manual,
            Self::Hourly { minute } => {
                when.minute = Some(*minute);
                Kind::Hourly
            }
            Self::Daily { time } => {
                when.time = clock(time);
                Kind::Daily
            }
            Self::Weekdays { time } => {
                when.time = clock(time);
                Kind::Weekdays
            }
            Self::Weekly { weekday, time } => {
                when.weekday = Some(*weekday);
                when.time = clock(time);
                Kind::Weekly
            }
            Self::Monthly { day, time } => {
                when.day = Some(*day);
                when.time = clock(time);
                Kind::Monthly
            }
            Self::Interval { minutes } => {
                when.minutes = Some(*minutes);
                Kind::Interval
            }
            Self::Cron { expression } => {
                when.cron = Some(expression.clone());
                Kind::Cron
            }
            Self::Once { at } => {
                when.at = Some(zone.to_datetime(*at).strftime("%Y-%m-%dT%H:%M").to_string());
                Kind::Once
            }
        };

        when
    }

    /// Whether changing the timezone changes when this runs.
    pub fn follows_the_clock(&self) -> bool {
        !matches!(self, Self::Manual | Self::Interval { .. } | Self::Once { .. })
    }

    pub fn is_once(&self) -> bool {
        matches!(self, Self::Once { .. })
    }

    /// Whether its only time has passed.
    pub fn is_over(&self, now: Timestamp) -> bool {
        matches!(self, Self::Once { at } if *at <= now)
    }
}

fn next_hour(minute: i8, zone: &TimeZone, now: Timestamp) -> Option<Timestamp> {
    let clock = zone.to_datetime(now);
    let ahead = (i64::from(minute) - i64::from(clock.minute())).rem_euclid(60);
    let ahead = if ahead == 0 { 60 } else { ahead };

    Timestamp::from_second(now.as_second() - i64::from(clock.second()) + ahead * 60).ok()
}

/// The next matching day. Each has one run, even when the clock skips or repeats the time.
fn next_day(time: Time, zone: &TimeZone, now: Timestamp, matches: impl Fn(Date) -> bool) -> Option<Timestamp> {
    zone.to_datetime(now)
        .date()
        .series(1.day())
        .take(63)
        .filter(|date| matches(*date))
        .filter_map(|date| place(date.to_datetime(time), zone))
        .find(|at| *at > now)
}

/// The moment a clock in this zone shows this time. One that's skipped moves past the gap, and of
/// one that comes twice, it's the first.
fn place(at: DateTime, zone: &TimeZone) -> Option<Timestamp> {
    zone.to_ambiguous_timestamp(at).compatible().ok()
}

fn next_cron(expression: &str, zone: &TimeZone, now: Timestamp) -> Option<Timestamp> {
    // The parser follows real time, so a repeated hour counts twice and a skipped one not at all.
    // That's right for something that runs every hour...
    if expression.split_whitespace().nth(1) == Some("*") {
        let crontab = parse_cron(expression, zone.iana_name().unwrap_or("UTC"))?;

        return Some(crontab.find_next(MakeTimestamp(now)).ok()?.timestamp());
    }

    // ...but not for a set hour, so read the clock on the wall as if it were UTC, and then find
    // the moment it shows that. Start a little earlier, in case it was just changed.
    let crontab = parse_cron(expression, "UTC")?;
    let mut wall = TimeZone::UTC.to_timestamp(zone.to_datetime(now)).ok()? - 3.hours();

    loop {
        wall = crontab.find_next(MakeTimestamp(wall)).ok()?.timestamp();
        let at = place(TimeZone::UTC.to_datetime(wall), zone)?;

        if at > now {
            return Some(at);
        }
    }
}

/// The parser reads a timezone from the end, so count the fields first.
fn parse_cron(expression: &str, zone: &str) -> Option<Crontab> {
    let five = expression.split_whitespace().count() == 5;

    five.then(|| cronexpr::parse_crontab(&format!("{expression} {zone}")).ok())
        .flatten()
}

fn read_cron(expression: &str, zone: &TimeZone, now: Timestamp) -> Result<String, BadSchedule> {
    let expression = expression.split_whitespace().collect::<Vec<_>>().join(" ");

    if expression.len() > 200 || parse_cron(&expression, "UTC").is_none() {
        return Err(bad(
            "cron",
            "That isn't a cron expression. It has five fields, like 0 9 * * 1-5.",
        ));
    }

    let Some(mut last) = next_cron(&expression, zone, now) else {
        return Err(bad("cron", "That never happens."));
    };

    // Enough of them to get past the end of an hour or a day...
    for _ in 0..60 {
        let Some(next) = next_cron(&expression, zone, last) else {
            break;
        };

        if next.as_second() - last.as_second() < i64::from(MIN_MINUTES) * 60 {
            return Err(bad("cron", "Leave 5 minutes or more between runs."));
        }

        last = next;
    }

    Ok(expression)
}

fn within(value: Option<i8>, from: i8, to: i8, field: &'static str, message: &'static str) -> Result<i8, BadSchedule> {
    value
        .filter(|value| (from..=to).contains(value))
        .ok_or_else(|| bad(field, message))
}

fn bad(field: &'static str, message: &'static str) -> BadSchedule {
    BadSchedule { field, message }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(time: &str) -> Timestamp {
        time.parse().expect("a time")
    }

    fn zone(name: &str) -> TimeZone {
        TimeZone::get(name).expect("a timezone")
    }

    /// The next few times, as the clock in that zone shows them.
    fn upcoming(schedule: &Schedule, zone_name: &str, from: &str, count: usize) -> Vec<String> {
        let zone = zone(zone_name);
        let mut now = at(from);

        (0..count)
            .map(|_| {
                now = schedule.next(Some(now), &zone, now).expect("a next time");
                now.to_zoned_datetime(zone.clone())
                    .strftime("%m-%d %H:%M %z")
                    .to_string()
            })
            .collect()
    }

    fn time(time: &str) -> Time {
        time.parse().expect("a time of day")
    }

    fn cron(expression: &str) -> Schedule {
        Schedule::Cron {
            expression: expression.to_owned(),
        }
    }

    #[test]
    fn a_daily_routine_runs_once_on_the_days_the_clock_changes() {
        // 02:30 doesn't exist on 28 March...
        for schedule in [Schedule::Daily { time: time("02:30") }, cron("30 2 * * *")] {
            assert_eq!(
                upcoming(&schedule, "Europe/Copenhagen", "2027-03-27T12:00:00Z", 2),
                ["03-28 03:30 +0200", "03-29 02:30 +0200"]
            );
            // ...and comes twice on 31 October.
            assert_eq!(
                upcoming(&schedule, "Europe/Copenhagen", "2027-10-30T12:00:00Z", 2),
                ["10-31 02:30 +0200", "11-01 02:30 +0100"]
            );
        }

        let morning = Schedule::Daily { time: time("08:00") };
        assert_eq!(
            upcoming(&morning, "America/New_York", "2027-03-13T14:00:00Z", 2),
            ["03-14 08:00 -0400", "03-15 08:00 -0400"]
        );
    }

    #[test]
    fn looking_again_during_the_repeated_hour_does_not_run_it_twice() {
        let zone = zone("Europe/Copenhagen");
        let second_time_around = at("2027-10-31T01:10:00Z");

        for schedule in [Schedule::Daily { time: time("02:30") }, cron("30 2 * * *")] {
            assert_eq!(
                schedule.next(None, &zone, second_time_around),
                Some(at("2027-11-01T01:30:00Z"))
            );
        }
    }

    #[test]
    fn something_that_runs_all_day_keeps_going_when_the_clock_changes() {
        for schedule in [Schedule::Hourly { minute: 30 }, cron("30 * * * *")] {
            assert_eq!(
                upcoming(&schedule, "Europe/Copenhagen", "2027-03-27T23:45:00Z", 3),
                ["03-28 01:30 +0100", "03-28 03:30 +0200", "03-28 04:30 +0200"]
            );
            assert_eq!(
                upcoming(&schedule, "Europe/Copenhagen", "2027-10-30T23:45:00Z", 3),
                ["10-31 02:30 +0200", "10-31 02:30 +0100", "10-31 03:30 +0100"]
            );
        }

        assert_eq!(
            upcoming(&cron("0 */2 * * *"), "Europe/Copenhagen", "2027-03-27T22:30:00Z", 3),
            ["03-28 00:00 +0100", "03-28 03:00 +0200", "03-28 04:00 +0200"]
        );
        assert_eq!(
            upcoming(&cron("0 * * * *"), "Europe/Copenhagen", "2027-03-28T00:30:00Z", 2),
            ["03-28 03:00 +0200", "03-28 04:00 +0200"]
        );
    }

    #[test]
    fn days_are_chosen_by_the_calendar_of_the_zone() {
        // Friday 25 December 2026, already Saturday in Tokyo...
        let from = "2026-12-25T20:00:00Z";

        assert_eq!(
            upcoming(&Schedule::Weekdays { time: time("09:00") }, "Asia/Tokyo", from, 2),
            ["12-28 09:00 +0900", "12-29 09:00 +0900"]
        );
        assert_eq!(
            upcoming(
                &Schedule::Weekly {
                    weekday: 7,
                    time: time("09:00")
                },
                "Asia/Tokyo",
                from,
                2
            ),
            ["12-27 09:00 +0900", "01-03 09:00 +0900"]
        );
    }

    #[test]
    fn a_short_month_uses_its_last_day() {
        let monthly = Schedule::Monthly {
            day: 31,
            time: time("09:00"),
        };

        assert_eq!(
            upcoming(&monthly, "UTC", "2027-01-31T10:00:00Z", 3),
            ["02-28 09:00 +0000", "03-31 09:00 +0000", "04-30 09:00 +0000"]
        );
    }

    #[test]
    fn an_interval_keeps_its_rhythm_and_skips_what_it_missed() {
        let schedule = Schedule::Interval { minutes: 45 };
        let last = at("2026-12-25T08:00:00Z");

        let next = |now: &str| schedule.next(Some(last), &TimeZone::UTC, at(now));

        assert_eq!(next("2026-12-25T08:00:10Z"), Some(at("2026-12-25T08:45:00Z")));
        assert_eq!(next("2026-12-25T11:00:00Z"), Some(at("2026-12-25T11:45:00Z")));
    }

    #[test]
    fn schedules_that_make_no_sense_are_refused() {
        let now = at("2026-12-25T08:00:00Z");
        let field = |when: When| when.read(&TimeZone::UTC, now).err().map(|bad| bad.field);
        let cron = |cron: &str| When {
            kind: Kind::Cron,
            cron: Some(cron.to_owned()),
            ..When::default()
        };

        for expression in [
            "",
            "nonsense",
            "* * * * *",
            "0,59 * * * *",
            "0 9 * * * Asia/Tokyo",
            "0 0 31 2 *",
        ] {
            assert_eq!(field(cron(expression)), Some("cron"), "{expression}");
        }

        for expression in ["*/5 * * * *", "0 9 * * 1-5", "0 9 1 JAN *", "0 9 29 2 *"] {
            assert_eq!(field(cron(expression)), None, "{expression}");
        }

        let once = |at: &str| When {
            kind: Kind::Once,
            at: Some(at.to_owned()),
            ..When::default()
        };
        assert_eq!(field(once("2026-12-25T07:59")), Some("at"));
        assert_eq!(field(once("tomorrow")), Some("at"));
        assert_eq!(field(once("2026-12-25T08:01")), None);

        for (minutes, refused) in [(4, Some("minutes")), (5, None)] {
            let when = When {
                kind: Kind::Interval,
                minutes: Some(minutes),
                ..When::default()
            };
            assert_eq!(field(when), refused);
        }

        let daily = When {
            kind: Kind::Daily,
            ..When::default()
        };
        assert_eq!(field(daily), Some("time"));
    }

    #[test]
    fn a_set_time_is_the_owners() {
        let when = When {
            kind: Kind::Once,
            at: Some("2026-12-26T09:00".to_owned()),
            ..When::default()
        };

        assert_eq!(
            when.read(&zone("Asia/Tokyo"), at("2026-12-25T08:00:00Z")),
            Ok(Schedule::Once {
                at: at("2026-12-26T00:00:00Z")
            })
        );
    }
}
