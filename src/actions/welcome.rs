//! What someone goes through once their account is new, and the list of what's left to do after that.

use std::time::Duration;

use laravel::ai::{self, Agent, FinishReason};
use laravel::db;
use serde::Serialize;

use crate::actions::{models, places};
use crate::ai::chosen_model::{ChosenModel, RunFailure};
use crate::models::{McpServer, ModelConnection, Place, Purpose, User};
use crate::services::sandbox::Sandbox;

/// Enough for a model that thinks first, and little enough for one with a small context.
const MAX_ANSWER: u32 = 2000;
const ANSWER_LIMIT: Duration = Duration::from_mins(1);

/// One part of the welcome, in their order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Step {
    Model,
    /// What each model does, once they connected their own.
    Defaults,
    Computer,
    Apps,
    Nano,
}

impl Step {
    pub fn read(name: &str) -> Option<Self> {
        match name {
            "model" => Some(Self::Model),
            "defaults" => Some(Self::Defaults),
            "computer" => Some(Self::Computer),
            "apps" => Some(Self::Apps),
            "nano" => Some(Self::Nano),
            _ => None,
        }
    }
}

/// Which parts someone gets, and which one they're on.
pub struct Way {
    pub step: Step,
    pub steps: Vec<Step>,
}

/// The way through the welcome for someone who wants this step, or else the first that isn't done.
pub async fn way(user: &User, runs_install: bool, has_nano: bool, wanted: Option<Step>) -> laravel::Result<Way> {
    let has_model = models::main_model(user).await?.name().is_some();
    let mut steps = Vec::new();

    // Whoever may use the server's model has nothing to do there, unless they look at it or connected their own...
    let has_own = ModelConnection::query()
        .filter(ModelConnection::user_id.eq(user.id))
        .exists()
        .await?;

    if runs_install || !has_model || has_own || wanted == Some(Step::Model) {
        steps.push(Step::Model);
    }
    if has_own {
        steps.push(Step::Defaults);
    }
    if runs_install {
        steps.push(Step::Computer);
    }
    steps.extend([Step::Apps, Step::Nano]);

    if let Some(step) = wanted.filter(|step| steps.contains(step)) {
        return Ok(Way { step, steps });
    }

    let has_app = has_app(user).await?;
    let step = if !has_model {
        Step::Model
    } else if runs_install && !has_app && !has_nano {
        // Nothing remembers that they looked at it, so what comes after it does...
        Step::Computer
    } else if !has_app {
        Step::Apps
    } else {
        Step::Nano
    };

    Ok(Way { step, steps })
}

/// They finished the welcome, or skipped it.
pub async fn end(user: &User) -> laravel::Result<()> {
    User::query()
        .filter(User::id.eq(user.id))
        .filter(User::welcomed_at.is_null())
        .update()
        .welcomed_at(laravel::now())
        .await?;

    Ok(())
}

/// They don't want to see what's left to do any more.
pub async fn put_away(user: &User) -> laravel::Result<()> {
    User::query()
        .filter(User::id.eq(user.id))
        .filter(User::setup_ended_at.is_null())
        .update()
        .setup_ended_at(laravel::now())
        .await?;

    Ok(())
}

/// What someone still has to do.
#[derive(Serialize)]
pub struct Setup {
    has_model: bool,
    has_nano: bool,
    has_app: bool,
}

/// The list for every page, or nothing during the welcome and once they put it away.
pub async fn setup(user: &User, has_model: bool, has_nano: bool) -> laravel::Result<Option<Setup>> {
    if user.welcomed_at.is_none() || user.setup_ended_at.is_some() {
        return Ok(None);
    }

    Ok(Some(Setup {
        has_model,
        has_nano,
        has_app: has_app(user).await?,
    }))
}

async fn has_app(user: &User) -> laravel::Result<bool> {
    McpServer::query().filter(McpServer::user_id.eq(user.id)).exists().await
}

/// Whether a nano ever answered them, which is when the app is worth installing. It says nothing about the list.
/// The conditions are those of the index `answered_runs`, word for word, or it isn't used.
pub async fn was_answered(user: &User) -> laravel::Result<bool> {
    let user_id = user.id;
    let found: Option<u64> = db::query!(
        "SELECT id FROM runs
        WHERE user_id = {user_id} AND status = 'completed' AND trigger IN ('message', 'mail', 'sms', 'group')
        LIMIT 1"
    )
    .scalar()
    .await?;

    Ok(found.is_some())
}

/// Whether nanos can have computers, for whoever runs the install.
#[derive(Serialize)]
pub struct ComputerCheck {
    place: &'static str,
    /// Whether the place answers, which `places::check` looks at. No computer is started for it.
    works: bool,
    problem: Option<String>,
    has_internet: bool,
    is_here: bool,
}

pub async fn check_computers(sandbox: &Sandbox) -> ComputerCheck {
    let place = sandbox.place();
    let problem = places::check(place, sandbox).await.err().map(|refusal| refusal.0);

    ComputerCheck {
        place: place.label(),
        works: problem.is_none(),
        problem,
        has_internet: !sandbox.is_offline(),
        is_here: place == Place::Local,
    }
}

pub struct Greeter;

#[ai::agent(max_steps = 1)]
impl Agent for Greeter {
    fn instructions(&self) -> String {
        "Someone tries out whether you can be reached. Answer with one short, friendly sentence.".to_owned()
    }
}

/// Ask someone's main model for a word, and return the name of the model that answered.
pub async fn test_model(user: &User) -> laravel::Result<String> {
    let model = ChosenModel::main(user).await?;
    let prompt = Greeter.prompt("Hello!").max_tokens(MAX_ANSWER).timeout(ANSWER_LIMIT);
    let response = model
        .apply(prompt, None, Purpose::Test)
        .await
        .map_err(|error| model.explain(error))?;

    if response.text.trim().is_empty() || response.finish_reason == FinishReason::ContentFilter {
        return Err(RunFailure::no_answer(response.finish_reason).into());
    }
    if let Some(step) = response.steps.last() {
        model.check_finished(step)?;
    }

    Ok(model.name().unwrap_or_default())
}
