use laravel::ai::{self, ToolContext};
use laravel::db;
use laravel::time::Timestamp;
use serde_json::{Value, json};

use super::super::NanoAgent;
use super::super::checker::{self, Verdict};
use super::questions::{OptionInput, ask};
use crate::actions::{goals, questions, routines};
use crate::models::{Goal, Run};

/// For the longest wait, so nothing sleeps for good.
const MAX_WAIT_MINUTES: u32 = 7 * 24 * 60;

/// How many minutes a check waits if the model for it doesn't answer.
const CHECK_AGAIN_AFTER: u32 = 15;
const NO_CHECK_YET: &str = "The model that checks this didn't answer, so it's tried again";

/// Say that all of what you keep at is done. Someone who hasn't seen your work checks it on your computer, and
/// tells you if something is missing. So say how you know that each part is done, and where to look. It can take a few minutes.
#[ai::tool(sequential)]
pub async fn finish_goal(
    agent: &NanoAgent,
    call: ToolContext,
    /// Each part of what your owner asked for, with what came of it and how you checked that: files, commands and
    /// their results, addresses.
    #[validate(min_length = 1, max_length = 10_000)]
    proof: String,
) -> laravel::Result<Value> {
    agent.check(&call, "finish_goal", json!({})).await?;

    let goal = goal(agent)?;
    let run_id = agent.gate.run_id();

    Ok(match checker::check(agent, goal, &proof).await? {
        Verdict::Done => {
            goals::finish(goal.id, run_id).await?;

            json!({ "done": true, "note": "The check agrees. Tell your owner what came of it." })
        }
        Verdict::Missing(missing) => {
            let may_try_again = goals::reject(goal.id, run_id, &shown(&missing)).await?;
            let note = if may_try_again {
                "It isn't done yet. See to what's missing, then use finish_goal again."
            } else {
                "The check still isn't satisfied, so your owner has to look at it. Tell them what's done and what the \
                 check misses, and end your turn."
            };

            json!({ "done": false, "missing": missing, "note": note })
        }
        Verdict::Unclear(why) => {
            goals::ask(goal.id, run_id, &shown(&why)).await?;

            json!({
                "done": false,
                "unclear": why,
                "note": "The check can't tell, so your owner has to look at it. Tell them what's done and how they \
                    can see that, and end your turn.",
            })
        }
        Verdict::NotNow => {
            // It counts like a check that found something, or this could go on for good...
            let may_try_again = goals::reject(goal.id, run_id, checker::NOT_CHECKED).await?;
            let note = if may_try_again {
                goals::wait(goal.id, CHECK_AGAIN_AFTER, NO_CHECK_YET).await?;

                "Nobody could check it now. You'll go on in a while, so end your turn, and use finish_goal again then."
            } else {
                "Nobody could check it, so your owner has to look at it. Tell them what's done and how they can see \
                 that, and end your turn."
            };

            json!({ "done": false, "note": note })
        }
    })
}

/// Go on later with what you keep at, because something needs time. End your turn after this: you get a new one when
/// the time has come, or when your owner writes. Look then whether it's there, and wait again if not, a little longer
/// each time.
#[ai::tool(sequential)]
pub async fn wait_for(
    agent: &NanoAgent,
    call: ToolContext,
    /// How many minutes, up to a week.
    minutes: u32,
    /// What you wait for, in a few words, in the language your owner writes in. They see it.
    #[validate(min_length = 1, max_length = 200)]
    reason: String,
) -> laravel::Result<Value> {
    agent.check(&call, "wait_for", json!({})).await?;

    if !(1..=MAX_WAIT_MINUTES).contains(&minutes) {
        return Err(laravel::abort_with(
            422,
            "Wait between a minute and a week. For longer, wait again then.",
        ));
    }

    let until: Timestamp = goals::wait(goal(agent)?.id, minutes, &reason).await?;
    let until = until.to_zoned_datetime(routines::zone(agent.gate.person()).await?);

    Ok(json!({
        "until": until.strftime("%A %-d %B %Y at %H:%M").to_string(),
        "note": "End your turn now. You'll go on then.",
    }))
}

/// Say that you can't go on with what you keep at before your owner has done or decided something. They hear about it
/// right away. Do everything first that doesn't need them.
#[ai::tool(sequential)]
pub async fn ask_owner(
    agent: &NanoAgent,
    call: ToolContext,
    /// What you need from them, in one or two sentences, in the language they write in.
    #[validate(min_length = 1, max_length = 500)]
    question: String,
    /// If they only have to choose, 2 to 4 answers to click. Leave it out for anything else. They can always type
    /// something else.
    options: Option<Vec<OptionInput>>,
) -> laravel::Result<Value> {
    agent.check(&call, "ask_owner", json!({})).await?;

    let (goal_id, run_id) = (goal(agent)?.id, agent.gate.run_id());

    let Some(options) = options.filter(|options| !options.is_empty()) else {
        goals::ask(goal_id, run_id, &question).await?;

        if let Some(run_id) = run_id {
            questions::replace(&Run::find_or_fail(run_id).await?).await?;
        }

        return Ok(json!({ "note": "Ask them in your reply too, with all they need to know, and end your turn." }));
    };

    // It only waits once there's something to click...
    let asked = db::transaction(async |_tx| {
        goals::ask(goal_id, run_id, &question).await?;

        ask(agent, &question, options).await
    })
    .await?;

    Ok(json!({
        "question": asked.id,
        "note": "They see the question with its options, so don't repeat it. Tell them in your reply what they need \
            to know to choose, and end your turn.",
    }))
}

fn goal(agent: &NanoAgent) -> laravel::Result<&Goal> {
    agent
        .goal
        .as_ref()
        .ok_or_else(|| laravel::abort_with(422, "You can't use this here."))
}

/// What its owner reads on the card, which has little room.
fn shown(said: &str) -> String {
    crate::actions::delegation::shortened(said, 500)
}
