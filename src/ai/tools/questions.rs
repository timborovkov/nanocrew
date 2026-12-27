use laravel::ai::{self, ToolContext};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::actions::questions;
use crate::ai::NanoAgent;
use crate::models::{Choice, Question};

#[derive(Clone, Debug, Serialize, Deserialize, ai::Schema)]
pub struct OptionInput {
    /// The answer in a few words, up to 80 characters. A click sends it as their message.
    pub label: String,
    /// What it means or leads to, in one short line, if the label doesn't say it.
    pub explanation: Option<String>,
}

/// Ask your owner to choose between a few answers, which they can click. They can always type something else instead.
/// Ask only when their answer changes what you do next and you can't find it out yourself. When one way is clearly
/// fine, take it and say so. Do everything first that doesn't need the answer, and end your turn after this: their
/// answer comes as their next message, maybe much later. It allows nothing: whatever needs their OK still asks for it.
#[ai::tool(sequential)]
pub async fn ask_question(
    agent: &NanoAgent,
    call: ToolContext,
    /// One question, in one or two sentences, in the language they write in.
    #[validate(min_length = 1, max_length = 500)]
    question: String,
    /// 2 to 4 answers that differ in what you'd do. Leave out ones like “something else”: they can type that.
    options: Vec<OptionInput>,
) -> laravel::Result<Value> {
    agent.check(&call, "ask_question", json!({})).await?;

    let asked = ask(agent, &question, options).await?;

    Ok(json!({
        "question": asked.id,
        "note": "They see the question with its options, so don't repeat it. Add what they need to know to choose, if \
            anything, and end your turn.",
    }))
}

pub(super) async fn ask(agent: &NanoAgent, question: &str, options: Vec<OptionInput>) -> laravel::Result<Question> {
    let Some(run_id) = agent.gate.run_id() else {
        return Err(laravel::abort_with(422, "You can't use this here."));
    };
    let options = options
        .into_iter()
        .map(|option| Choice {
            label: option.label,
            about: option.explanation,
        })
        .collect();

    questions::ask(&agent.nano, run_id, question, options).await
}
