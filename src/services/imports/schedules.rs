//! What starts a routine from another app, as far as something here can do the same.

use laravel::time::Timestamp;
use laravel::time::tz::TimeZone;

use super::raw::Routine;
use crate::models::{GithubEvent, Kind, When};

#[derive(Debug, Default, PartialEq)]
pub struct Starts {
    pub when: Option<When>,
    pub webhook: bool,
    pub github: Vec<GithubEvent>,
    /// What its owner has to do before it can start by itself.
    pub to_do: Vec<String>,
}

pub fn read(routine: &Routine, zone: &TimeZone, now: Timestamp) -> Starts {
    if ["", "schedule", "scheduled", "time", "cron", "interval"].contains(&routine.trigger.as_str()) {
        return scheduled(routine, zone, now);
    }

    let mut starts = on_event(routine);

    // It can have both...
    if !routine.cron.is_empty() {
        let scheduled = scheduled(routine, zone, now);
        starts.when = scheduled.when;
        starts.to_do.extend(scheduled.to_do);
    }

    starts
}

fn on_event(routine: &Routine) -> Starts {
    match routine.trigger.as_str() {
        "webhook" | "linear" | "sentry" | "pagerduty" => {
            let from = match routine.trigger.as_str() {
                "linear" => "Linear",
                "sentry" => "Sentry",
                "pagerduty" => "PagerDuty",
                _ => "whatever starts it",
            };

            Starts {
                webhook: true,
                to_do: vec![format!(
                    "Make a key for its webhook, and give the address and the key to {from}.{}",
                    was(&routine.details)
                )],
                ..Starts::default()
            }
        }
        "github" | "git" => Starts {
            github: events(&routine.details),
            to_do: vec![format!(
                "Make a key for GitHub, and add the webhook in the repository’s settings.{}",
                was(&routine.details)
            )],
            ..Starts::default()
        },
        "manual" => Starts::default(),
        other => {
            let started = match other {
                "email" => "An email",
                "slack" => "A Slack message",
                _ => "Something Nanocrew doesn’t know",
            };
            let said = [&routine.details, &routine.said]
                .into_iter()
                .find(|said| !said.is_empty());

            Starts {
                to_do: vec![format!(
                    "{started} started it. Pick something else, such as a schedule or a webhook.{}",
                    was(said.map_or("", String::as_str))
                )],
                ..Starts::default()
            }
        }
    }
}

fn was(details: &str) -> String {
    if details.is_empty() {
        String::new()
    } else {
        format!(" It had this: “{details}”")
    }
}

fn scheduled(routine: &Routine, zone: &TimeZone, now: Timestamp) -> Starts {
    let when = match routine.minutes {
        Some(minutes) => When {
            kind: Kind::Interval,
            minutes: Some(minutes),
            ..When::default()
        },
        None => when(&routine.cron),
    };

    if routine.cron.is_empty() && routine.minutes.is_none() || when.read(zone, now).is_err() {
        let said = [&routine.said, &routine.cron].into_iter().find(|said| !said.is_empty());

        return Starts {
            to_do: vec![match said {
                Some(said) => format!("Set when it runs. It had this: “{said}”"),
                None => "Set when it runs. The import doesn’t say.".to_owned(),
            }],
            ..Starts::default()
        };
    }

    let here = zone.iana_name().unwrap_or("UTC");
    let is_elsewhere = !routine.timezone.is_empty() && !routine.timezone.eq_ignore_ascii_case(here);

    Starts {
        when: Some(when),
        to_do: is_elsewhere
            .then(|| {
                format!(
                    "Check its times. They were for {}, and here they go by your timezone, {here}.",
                    routine.timezone
                )
            })
            .into_iter()
            .collect(),
        ..Starts::default()
    }
}

/// A cron expression as the schedule someone would pick here, if there is one.
fn when(cron: &str) -> When {
    let cron = match cron.trim().to_lowercase().as_str() {
        "@hourly" => "0 * * * *",
        "@daily" | "@midnight" => "0 0 * * *",
        "@weekly" => "0 0 * * 0",
        "@monthly" => "0 0 1 * *",
        _ => cron.trim(),
    };
    let fields: Vec<&str> = cron.split_whitespace().collect();
    let number = |field: &str| field.parse::<i8>().ok().filter(|number| *number >= 0);
    let as_it_is = || When {
        kind: Kind::Cron,
        cron: Some(cron.to_owned()),
        ..When::default()
    };
    let [minute, hour, day, "*", weekday] = fields[..] else {
        return as_it_is();
    };
    let Some(minute) = number(minute).filter(|minute| *minute < 60) else {
        return as_it_is();
    };

    if (hour, day, weekday) == ("*", "*", "*") {
        return When {
            kind: Kind::Hourly,
            minute: Some(minute),
            ..When::default()
        };
    }

    let Some(hour) = number(hour).filter(|hour| *hour < 24) else {
        return as_it_is();
    };
    let at = |kind| When {
        kind,
        time: Some(format!("{hour:02}:{minute:02}")),
        ..When::default()
    };

    match (day, weekday) {
        ("*", "*") => at(Kind::Daily),
        ("*", "1-5") => at(Kind::Weekdays),
        ("*", weekday) => match number(weekday) {
            Some(weekday @ 0..=7) => When {
                weekday: Some(if weekday == 0 { 7 } else { weekday }),
                ..at(Kind::Weekly)
            },
            _ => as_it_is(),
        },
        // Cron leaves out months without that day, and a monthly schedule doesn't...
        (day, "*") => match number(day) {
            Some(day @ 1..=28) => When {
                day: Some(day),
                ..at(Kind::Monthly)
            },
            _ => as_it_is(),
        },
        _ => as_it_is(),
    }
}

/// What on GitHub started it, by the words it was described with. All of it, if they don't say.
fn events(details: &str) -> Vec<GithubEvent> {
    let details = details.to_lowercase();
    let mentions = |words: &[&str]| words.iter().any(|word| details.contains(word));
    let found: Vec<GithubEvent> = [
        (GithubEvent::Push, mentions(&["push", "commit"])),
        (GithubEvent::Issues, mentions(&["issue"])),
        (
            GithubEvent::PullRequest,
            mentions(&["pull request", "pull_request", "pull-request", "merge"])
                || details
                    .split(|char: char| !char.is_alphanumeric())
                    .any(|word| matches!(word, "pr" | "prs")),
        ),
    ]
    .into_iter()
    .filter_map(|(event, is_named)| is_named.then_some(event))
    .collect();

    if found.is_empty() {
        GithubEvent::ALL.to_vec()
    } else {
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn starts(routine: &Routine) -> Starts {
        let zone = TimeZone::get("Europe/Berlin").expect("a timezone");

        read(routine, &zone, "2030-01-01T00:00:00Z".parse().expect("a time"))
    }

    fn cron(cron: &str) -> Starts {
        starts(&Routine {
            cron: cron.to_owned(),
            said: "now and then".to_owned(),
            ..Routine::default()
        })
    }

    #[test]
    fn turns_cron_into_what_people_pick() {
        for (expression, kind) in [
            ("5 * * * *", Kind::Hourly),
            ("30 8 * * *", Kind::Daily),
            ("0 8 * * 1-5", Kind::Weekdays),
            ("0 8 * * 0", Kind::Weekly),
            ("0 8 1 * *", Kind::Monthly),
            ("@daily", Kind::Daily),
            ("0 8 31 * *", Kind::Cron),
            ("0 8 1 * 1", Kind::Cron),
            ("*/15 * * * *", Kind::Cron),
            ("0 8,12 * * *", Kind::Cron),
        ] {
            let starts = cron(expression);

            assert_eq!(starts.when.expect(expression).kind, kind, "{expression}");
            assert!(starts.to_do.is_empty(), "{expression}");
        }

        let sunday = cron("0 8 * * 0").when.expect("a schedule");
        assert_eq!((sunday.weekday, sunday.time.as_deref()), (Some(7), Some("08:00")));
    }

    #[test]
    fn says_what_it_cannot_read() {
        for expression in [
            "",
            "* * * * *",
            "every day",
            "0 0 8 * * *",
            "61 8 * * *",
            "0 25 * * *",
            "0 0 30 2 *",
        ] {
            let starts = cron(expression);

            assert_eq!(starts.when, None, "{expression}");
            assert_eq!(starts.to_do, ["Set when it runs. It had this: “now and then”"]);
        }
    }

    #[test]
    fn says_when_times_were_for_another_timezone() {
        let routine = |timezone: &str| Routine {
            cron: "0 8 * * *".to_owned(),
            timezone: timezone.to_owned(),
            ..Routine::default()
        };

        assert!(starts(&routine("Europe/Berlin")).to_do.is_empty());
        assert_eq!(
            starts(&routine("America/New_York")).to_do,
            ["Check its times. They were for America/New_York, and here they go by your timezone, Europe/Berlin."]
        );
    }

    #[test]
    fn knows_what_can_start_one_here() {
        let on = |trigger: &str, details: &str| {
            starts(&Routine {
                trigger: trigger.to_owned(),
                details: details.to_owned(),
                ..Routine::default()
            })
        };

        assert!(on("sentry", "").webhook);

        // A schedule beside it isn't lost...
        let both = starts(&Routine {
            trigger: "webhook".to_owned(),
            cron: "0 8 * * *".to_owned(),
            ..Routine::default()
        });
        assert!(both.webhook && both.when.is_some());

        assert_eq!(on("github", "new PRs in ann/shop").github, [GithubEvent::PullRequest]);
        assert_eq!(on("github", "ann/shop").github, GithubEvent::ALL);

        let email = on("email", "from ann");
        assert_eq!((email.when, email.webhook, email.github.len()), (None, false, 0));
        assert_eq!(
            email.to_do,
            ["An email started it. Pick something else, such as a schedule or a webhook. It had this: “from ann”"]
        );
    }
}
