use std::iter::successors;

use cronexpr::{Crontab, MakeTimestamp};
use laravel::ai;
use laravel::db;
use laravel::prelude::*;
use laravel::time::civil::{Date, DateTime, Time};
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

/// What a field may hold, and what to say when it doesn't.
struct Rule<T> {
    field: &'static str,
    from: T,
    to: T,
    message: &'static str,
}

const MINUTE: Rule<i8> = Rule {
    field: "minute",
    from: 0,
    to: 59,
    message: "Choose a minute from 0 to 59.",
};
const WEEKDAY: Rule<i8> = Rule {
    field: "weekday",
    from: 1,
    to: 7,
    message: "Choose a day of the week.",
};
const DAY: Rule<i8> = Rule {
    field: "day",
    from: 1,
    to: 31,
    message: "Choose a day from 1 to 31.",
};
const MINUTES: Rule<u32> = Rule {
    field: "minutes",
    from: MIN_MINUTES,
    to: MAX_MINUTES,
    message: "Choose 5 minutes or more, up to a year.",
};
const IN_MINUTES: Rule<u32> = Rule {
    field: "in_minutes",
    from: 1,
    to: MAX_MINUTES,
    message: "Choose between 1 minute and a year from now.",
};

impl<T: PartialOrd> Rule<T> {
    fn check(&self, value: Option<T>) -> Result<T, BadSchedule> {
        match value {
            Some(value) if self.from <= value && value <= self.to => Ok(value),
            _ => refuse(self.field, self.message),
        }
    }
}

fn refuse<T>(field: &'static str, message: &'static str) -> Result<T, BadSchedule> {
    Err(BadSchedule { field, message })
}

/// How a time of day and a moment are written.
const CLOCK: &str = "%H:%M";
const MOMENT: &str = "%Y-%m-%dT%H:%M";

impl When {
    pub fn read(&self, zone: &TimeZone, now: Timestamp) -> Result<Schedule, BadSchedule> {
        match self.kind {
            Kind::Manual => Ok(Schedule::Manual),
            Kind::Hourly => MINUTE.check(self.minute).map(|minute| Schedule::Hourly { minute }),
            Kind::Daily => self.time().map(|time| Schedule::Daily { time }),
            Kind::Weekdays => self.time().map(|time| Schedule::Weekdays { time }),
            Kind::Weekly => {
                let weekday = WEEKDAY.check(self.weekday)?;

                self.time().map(|time| Schedule::Weekly { weekday, time })
            }
            Kind::Monthly => {
                let day = DAY.check(self.day)?;

                self.time().map(|time| Schedule::Monthly { day, time })
            }
            Kind::Interval => MINUTES
                .check(self.minutes)
                .map(|minutes| Schedule::Interval { minutes }),
            Kind::Cron => self
                .expression(zone, now)
                .map(|expression| Schedule::Cron { expression }),
            Kind::Once => self.moment(zone, now).map(|at| Schedule::Once { at }),
        }
    }

    fn time(&self) -> Result<Time, BadSchedule> {
        let written = self.time.as_deref().unwrap_or_default().trim();

        Time::strptime(CLOCK, written).or_else(|_| refuse("time", "Choose a time, like 08:30."))
    }

    fn moment(&self, zone: &TimeZone, now: Timestamp) -> Result<Timestamp, BadSchedule> {
        if self.in_minutes.is_some() {
            let minutes = IN_MINUTES.check(self.in_minutes)?;

            return Ok(now + i64::from(minutes).minutes());
        }

        let written = self.at.as_deref().unwrap_or_default().trim();
        let shown = DateTime::strptime(MOMENT, written).ok();

        match shown.and_then(|shown| moment_of(shown, zone)) {
            Some(at) if at > now => Ok(at),
            Some(_) => refuse("at", "Choose a time that hasn't passed yet."),
            None => refuse("at", "Choose a date and time."),
        }
    }

    fn expression(&self, zone: &TimeZone, now: Timestamp) -> Result<String, BadSchedule> {
        let written = self.cron.as_deref().unwrap_or_default();
        let fields: Vec<&str> = written.split_whitespace().collect();
        let expression = fields.join(" ");

        let Some(cron) = Cron::parse(&expression).filter(|_| expression.len() <= 200) else {
            return refuse(
                "cron",
                "That isn't a cron expression. It has five fields, like 0 9 * * 1-5.",
            );
        };

        // Enough of them to get past the end of an hour or a day...
        let runs: Vec<Timestamp> = successors(cron.next(zone, now), |last| cron.next(zone, *last))
            .take(61)
            .collect();

        if runs.is_empty() {
            return refuse("cron", "That never happens.");
        }

        let least = i64::from(MIN_MINUTES) * 60;

        if runs
            .windows(2)
            .any(|two| two[1].as_second() - two[0].as_second() < least)
        {
            return refuse("cron", "Leave 5 minutes or more between runs.");
        }

        Ok(expression)
    }
}

impl Schedule {
    /// The first time after `now`. `last` is when it was due before, which intervals count from.
    pub fn next(&self, last: Option<Timestamp>, zone: &TimeZone, now: Timestamp) -> Option<Timestamp> {
        match self {
            Self::Manual => None,
            Self::Once { at } => Some(*at).filter(|at| *at > now),
            Self::Interval { minutes } => {
                let every = i64::from(*minutes) * 60;
                let due = last.unwrap_or(now).as_second();
                let late = (now.as_second() - due).max(0);

                Timestamp::from_second(due + late - late % every + every).ok()
            }
            // Whole minutes from here, because every offset in use is one of those too...
            Self::Hourly { minute } => {
                let clock = zone.to_datetime(now);
                let wait = match minute - clock.minute() {
                    wait @ 1.. => wait,
                    wait => wait + 60,
                };

                Timestamp::from_second(now.as_second() + i64::from(wait) * 60 - i64::from(clock.second())).ok()
            }
            Self::Cron { expression } => Cron::parse(expression)?.next(zone, now),
            Self::Daily { time } | Self::Weekdays { time } | Self::Weekly { time, .. } | Self::Monthly { time, .. } => {
                let mut day = zone.to_datetime(now).date();

                // A month can start right after its only day, so look at two of them...
                for _ in 0..63 {
                    if self.falls_on(day)
                        && let Some(at) = moment_of(day.to_datetime(*time), zone).filter(|at| *at > now)
                    {
                        return Some(at);
                    }

                    day = day.tomorrow().ok()?;
                }

                None
            }
        }
    }

    /// Whether a schedule with a time of day has that day. Each day gets one run at most, even when
    /// the clock skips the time or shows it twice.
    fn falls_on(&self, date: Date) -> bool {
        let weekday = date.weekday().to_monday_one_offset();

        match self {
            Self::Daily { .. } => true,
            Self::Weekdays { .. } => weekday <= 5,
            Self::Weekly { weekday: chosen, .. } => weekday == *chosen,
            Self::Monthly { day, .. } => date.day() == *day || (date.day() < *day && date == date.last_of_month()),
            _ => false,
        }
    }

    /// The schedule the way it was written down, to read or change.
    pub fn written(&self, zone: &TimeZone) -> When {
        let clock = |time: &Time| Some(time.strftime(CLOCK).to_string());
        let empty = When::default;

        match self {
            Self::Manual => empty(),
            Self::Hourly { minute } => When {
                kind: Kind::Hourly,
                minute: Some(*minute),
                ..empty()
            },
            Self::Daily { time } => When {
                kind: Kind::Daily,
                time: clock(time),
                ..empty()
            },
            Self::Weekdays { time } => When {
                kind: Kind::Weekdays,
                time: clock(time),
                ..empty()
            },
            Self::Weekly { weekday, time } => When {
                kind: Kind::Weekly,
                weekday: Some(*weekday),
                time: clock(time),
                ..empty()
            },
            Self::Monthly { day, time } => When {
                kind: Kind::Monthly,
                day: Some(*day),
                time: clock(time),
                ..empty()
            },
            Self::Interval { minutes } => When {
                kind: Kind::Interval,
                minutes: Some(*minutes),
                ..empty()
            },
            Self::Cron { expression } => When {
                kind: Kind::Cron,
                cron: Some(expression.clone()),
                ..empty()
            },
            Self::Once { at } => When {
                kind: Kind::Once,
                at: Some(zone.to_datetime(*at).strftime(MOMENT).to_string()),
                ..empty()
            },
        }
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

/// The moment a clock in this zone shows this. One that's skipped moves past the gap, and of one
/// that comes twice, it's the first.
fn moment_of(shown: DateTime, zone: &TimeZone) -> Option<Timestamp> {
    zone.to_ambiguous_timestamp(shown).compatible().ok()
}

/// An expression with five fields.
struct Cron<'a> {
    fields: &'a str,
    every_hour: bool,
}

impl<'a> Cron<'a> {
    fn parse(fields: &'a str) -> Option<Self> {
        let mut each = fields.split_whitespace();
        let every_hour = each.nth(1) == Some("*");

        // The parser would take a sixth for a timezone...
        (each.count() == 3).then_some(())?;

        let cron = Self { fields, every_hour };
        cron.in_zone("UTC")?;

        Some(cron)
    }

    fn in_zone(&self, zone: &str) -> Option<Crontab> {
        cronexpr::parse_crontab(&format!("{} {zone}", self.fields)).ok()
    }

    /// The parser goes by real time, so it runs twice in an hour that repeats and not at all in one
    /// that's skipped. That's right for something that runs every hour, but not for a set one.
    fn next(&self, zone: &TimeZone, now: Timestamp) -> Option<Timestamp> {
        if self.every_hour {
            return after(&self.in_zone(zone.iana_name().unwrap_or("UTC"))?, now);
        }

        // So ask what the clock on the wall would show, on a clock that never changes. Start a few
        // hours back, in case the real one just did...
        let shown = |at| TimeZone::UTC.to_datetime(at);
        let crontab = self.in_zone("UTC")?;
        let start = TimeZone::UTC.to_timestamp(zone.to_datetime(now)).ok()? - 3.hours();

        successors(after(&crontab, start), |last| after(&crontab, *last))
            .map_while(|at| moment_of(shown(at), zone))
            .find(|at| *at > now)
    }
}

fn after(crontab: &Crontab, at: Timestamp) -> Option<Timestamp> {
    crontab.find_next(MakeTimestamp(at)).ok().map(|next| next.timestamp())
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
