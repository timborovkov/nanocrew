//! The command that looks whether a routine has anything to do, before any model is asked. So a routine that looks
//! often costs nothing while there's nothing new.

use std::time::Duration;

use laravel::model::update;
use serde_json::json;

use crate::actions::approvals::Gate;
use crate::actions::github_access;
use crate::actions::webhooks::Sent;
use crate::models::{CheckResult, Nano, Person, Routine, Run, Trigger, Wait};
use crate::services::approvals::Verdict;
use crate::services::sandbox::{CommandOutput, Sandbox, With, quote};

/// It holds up everything else the nano has to do, so it has to be short.
const LONGEST: Duration = Duration::from_secs(60);

/// How much of what a broken one said its owner gets to see.
const KEPT_CHARS: usize = 1_000;

/// How a check ends that found nothing and had something to say about errors.
const ONLY_ERRORS: i32 = 120;

/// Whether a run goes on to its model.
#[derive(Debug, PartialEq, Eq)]
pub enum Next {
    Work,
    /// There's nothing to do, and nobody waits for an answer.
    Skip,
    /// It can't say, for this reason.
    Fail(String),
}

/// What came of one look.
struct Look {
    checked: CheckResult,
    said: String,
    /// What to tell the owner about one that's broken.
    trouble: Option<String>,
}

impl Look {
    fn broken(trouble: impl Into<String>, said: impl Into<String>) -> Self {
        Self {
            checked: CheckResult::Broken,
            said: said.into(),
            trouble: Some(trouble.into()),
        }
    }
}

/// Look whether a routine's run has anything to do, if its routine has a check.
pub async fn look(run: &mut Run, nano: &Nano) -> laravel::Result<Next> {
    // One that was interrupted has begun already, and a check that remembers what it has seen wouldn't find it again...
    if run.trigger != Trigger::Routine || run.prompt_saved || run.checked == Some(CheckResult::Found) {
        return Ok(Next::Work);
    }

    let routine = match run.routine_id {
        Some(id) => Routine::find(id).await?,
        None => None,
    };
    let Some((routine, check)) = routine.and_then(|routine| {
        let check = routine.check_command.clone()?;

        Some((routine, check))
    }) else {
        return Ok(Next::Work);
    };

    let Look { checked, said, trouble } = try_out(run, nano, &routine, &check).await?;
    let said = match checked {
        CheckResult::Found => Some(Sent::new(&said, said.len() as u64).text).filter(|said| !said.trim().is_empty()),
        CheckResult::Nothing => None,
        CheckResult::Broken => Some(said.chars().take(KEPT_CHARS).collect::<String>()).filter(|said| !said.is_empty()),
    };
    // It may have read a page or a mail...
    let outside = run.outside || checked == CheckResult::Found && said.is_some();

    update!(run {
        checked: Some(checked),
        check_said: said,
        outside: outside,
    })
    .await?;

    Ok(match trouble {
        // Its owner has to hear that the time is up, whatever became of the check...
        Some(trouble) if run.wait != Some(Wait::Late) => Next::Fail(trouble),
        _ if run.is_skipped() => Next::Skip,
        _ => Next::Work,
    })
}

async fn try_out(run: &Run, nano: &Nano, routine: &Routine, check: &str) -> laravel::Result<Look> {
    // The rules may have changed since someone said yes to it...
    if let Verdict::Refuse(_) = Gate::of(run).refresh(nano).await?.decide("run_command", &json!({})) {
        return Ok(Look::broken(
            format!(
                "Its check can’t run, because {} may not run commands any more.",
                nano.name
            ),
            "",
        ));
    }

    let person = Person::from(run);
    // Nobody has looked at a marked one, so it gets no account...
    let token = if routine.check_after_outside {
        None
    } else {
        github_access::token_for(nano, person, Some(run.id)).await?
    };
    let sandbox = laravel::resolve::<Sandbox>().await?;
    let with = With {
        github: token.as_deref(),
        ..With::default()
    };
    let done = sandbox
        .run_with(&nano.sandbox, &wrapped(check), Some(run.id), Some(LONGEST), with)
        .await;
    let done = match done {
        Ok(done) => done,
        Err(error) => {
            laravel::report(error);

            return Ok(Look::broken(
                format!("Its check couldn’t run, because {}’s computer didn’t work.", nano.name),
                "",
            ));
        }
    };

    if let Some(id) = &done.running {
        sandbox.stop_command(&nano.sandbox, id).await?;
    }

    Ok(judge(CommandOutput {
        output: github_access::without_token(&done.output, token.as_deref()),
        ..done
    }))
}

/// A warning beside news isn't news itself, so that's left out. But errors and nothing else mean that it's broken: a
/// shell only tells how the last command of a pipe ended.
fn wrapped(check: &str) -> String {
    format!(
        "said=$(mktemp); errors=$(mktemp); sh -c {} >\"$said\" 2>\"$errors\"; code=$?; \
         [ $code -ne 0 ] || [ ! -s \"$errors\" ] || grep -q '[^[:space:]]' \"$said\" || code={ONLY_ERRORS}; \
         cat \"$said\"; [ $code -eq 0 ] || cat \"$errors\"; rm -f \"$said\" \"$errors\"; exit $code",
        quote(check)
    )
}

fn judge(done: CommandOutput) -> Look {
    let is_silent = done.output.trim().is_empty();

    match done.exit_code {
        _ if done.running.is_some() => Look::broken(
            format!(
                "Its check took longer than {} seconds, so it was stopped.",
                LONGEST.as_secs()
            ),
            done.output,
        ),
        Some(0) if !is_silent => Look {
            checked: CheckResult::Found,
            said: done.output,
            trouble: None,
        },
        // That's how grep and test say no...
        Some(0 | 1) if is_silent => Look {
            checked: CheckResult::Nothing,
            said: String::new(),
            trouble: None,
        },
        Some(ONLY_ERRORS) => Look::broken("Its check found nothing, but something in it went wrong.", done.output),
        Some(code) => Look::broken(
            format!("Its check didn’t work. It ended with exit code {code}."),
            done.output,
        ),
        None => Look::broken("Its check was cut off.", done.output),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_check_says_decides() {
        let done = |exit_code, output: &str| CommandOutput {
            exit_code,
            output: output.to_owned(),
            truncated: false,
            running: None,
        };

        for (done, checked) in [
            (done(Some(0), "3 new\n"), CheckResult::Found),
            (done(Some(0), " \n"), CheckResult::Nothing),
            (done(Some(1), ""), CheckResult::Nothing),
            (done(Some(1), "no such file"), CheckResult::Broken),
            (done(Some(127), ""), CheckResult::Broken),
            (done(Some(ONLY_ERRORS), "no such file"), CheckResult::Broken),
            (done(None, ""), CheckResult::Broken),
        ] {
            let look = judge(done);

            assert_eq!(look.checked, checked);
            assert_eq!(look.trouble.is_some(), checked == CheckResult::Broken);
        }
    }

    #[test]
    fn warnings_are_no_news_and_errors_alone_are_trouble() {
        let run = |check: &str| {
            let done = std::process::Command::new("sh")
                .args(["-c", &wrapped(check)])
                .output()
                .expect("a shell");

            (done.status.code(), String::from_utf8_lossy(&done.stdout).into_owned())
        };

        assert_eq!(run("true"), (Some(0), String::new()));
        assert_eq!(
            run("{ echo expired >&2; exit 1; } | cat"),
            (Some(ONLY_ERRORS), "expired\n".to_owned())
        );
        assert_eq!(
            run("echo 'it'\"'\"'s new'; echo careful >&2"),
            (Some(0), "it's new\n".to_owned())
        );
        assert_eq!(run("echo broken >&2; exit 2"), (Some(2), "broken\n".to_owned()));
        assert_eq!(run("echo a | grep b"), (Some(1), String::new()));
    }
}
