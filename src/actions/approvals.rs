use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use laravel::ai::{Decision, Decisions, PendingApproval};
use laravel::model::create;
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::Value;

use crate::actions::transcripts::Transcript;
use crate::actions::uploads;
use crate::ai::memory::Shown;
use crate::ai::reviewer::{self, Action, OwnerWords};
use crate::ai::{ChosenModel, RunFailure};
use crate::models::{ApprovalRule, Effect, Entry, Finding, Memory, Nano, Reviewed, RuleKind, Run, RunStatus, User};
use crate::services::approvals::{Declared, Lasting, Reach, Rule, Standing, Verdict};

/// How many of the owner's earlier messages the checking model reads, and how old they may be.
const EARLIER_MESSAGES: usize = 3;
const EARLIER_FOR: Duration = Duration::from_secs(2 * 60 * 60);

/// What a run knows about asking, kept up to date before every step and shared by its agents.
#[derive(Clone, Default)]
pub struct Gate(Arc<Mutex<Option<Standing>>>);

impl Gate {
    /// Read the rules again, and whether outside content has come in.
    pub async fn refresh(&self, nano: &Nano) -> laravel::Result<Standing> {
        let mut now = standing(nano).await?;
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);

        // Within one run it never goes back, however much comes after it...
        now.outside |= kept.as_ref().is_some_and(|kept| kept.outside);
        *kept = Some(now.clone());

        Ok(now)
    }

    /// Whether a call has to wait. Before anything is known, it does.
    pub fn holds(&self, tool: &str, arguments: &Value) -> bool {
        let standing = self.0.lock().unwrap_or_else(PoisonError::into_inner);

        standing
            .as_ref()
            .is_none_or(|standing| standing.decide(tool, arguments) != Verdict::Allow)
    }

    pub fn refuses_page(&self, address: &str) -> Option<String> {
        let standing = self.0.lock().unwrap_or_else(PoisonError::into_inner);

        standing.as_ref()?.refuses_page(address)
    }
}

/// What applies to a nano now. Its settings may have changed since the caller loaded it.
async fn standing(nano: &Nano) -> laravel::Result<Standing> {
    let nano = Nano::find_or_fail(nano.id).await?;
    let mode = match nano.approval_mode {
        Some(mode) => mode,
        None => User::find_or_fail(nano.user_id).await?.approval_mode,
    };

    Ok(Standing {
        mode,
        rules: rules(nano.user_id)
            .await?
            .into_iter()
            .map(|rule| Rule {
                kind: rule.kind,
                value: rule.value,
                effect: rule.effect,
            })
            .collect(),
        outside: has_outside_content(&nano).await?,
    })
}

/// Whether a stranger may have written anything the model is about to read.
///
/// This is worked out from the saved conversation each time, so a restart can't lose it. It clears
/// only once outside content is out of the model's sight, as in Rakazo. The transcript covers twice
/// as many messages as the model gets, so by then the replies that were written while the model
/// could still see it are gone too.
async fn has_outside_content(nano: &Nano) -> laravel::Result<bool> {
    let transcript = Transcript::load(nano).await?;

    // The owner may have sent a file without having read it...
    Ok(transcript.brings_outside() || !uploads::of_runs(transcript.run_ids()).await?.is_empty())
}

/// What happens to the calls a run stopped for.
pub enum Settled {
    /// None of them need the owner.
    Resume(Decisions),
    /// At least one does, so all of them wait.
    Waiting(Vec<Reviewed>),
}

/// Go through the calls a nano is waiting on. Blocked ones are refused, the checking model answers
/// those it may, and the rest go to the owner.
pub async fn settle(run: &Run, nano: &Nano, gate: &Gate, shown: &Shown, may_review: bool) -> laravel::Result<Settled> {
    let pending = Transcript::load(nano).await?.pending_approvals();
    let standing = gate.refresh(nano).await?;
    let mut reviewed = Vec::with_capacity(pending.len());

    for call in pending {
        let entry = entry(shown, &call).await?;
        let finding = match standing.decide(&call.tool, &call.arguments) {
            Verdict::Allow => Finding::Passed,
            Verdict::Refuse(reason) => Finding::Refused(reason),
            Verdict::Ask => Finding::Asked(None),
            Verdict::Review if !may_review => Finding::Asked(Some(
                "It has done a lot in one go, so have a look before it carries on.".into(),
            )),
            Verdict::Review => {
                let action = Action {
                    tool: &call.tool,
                    arguments: &call.arguments,
                    entry: entry.as_ref(),
                };

                check(run, nano, &action).await?
            }
        };

        reviewed.push(Reviewed {
            call: call.id,
            tool: call.tool,
            arguments: call.arguments,
            finding,
            entry,
        });
    }

    if reviewed.iter().any(needs_owner) {
        return Ok(Settled::Waiting(reviewed));
    }

    Ok(Settled::Resume(reviewed.into_iter().fold(
        Decisions::new(),
        |decisions, item| {
            let decision = match item.finding {
                Finding::Passed => Decision::approve(),
                Finding::Refused(reason) => Decision::reject(reason),
                Finding::Asked(_) => Decision::reject("Your owner hasn't answered this."),
            };

            decisions.with(item.call, decision)
        },
    )))
}

fn needs_owner(item: &Reviewed) -> bool {
    matches!(item.finding, Finding::Asked(_))
}

async fn check(run: &Run, nano: &Nano, action: &Action<'_>) -> laravel::Result<Finding> {
    let model = match ChosenModel::for_approvals(nano.user_id).await {
        Ok(model) => model,
        Err(error) => {
            let reason = RunFailure::reason(&error).to_owned();
            laravel::report(error);

            return Ok(Finding::Asked(Some(reason)));
        }
    };
    let words = owner_words(run).await?;

    Ok(match reviewer::review(model.as_ref(), nano, &words, action).await {
        Some(reason) => Finding::Asked(Some(reason)),
        None => Finding::Passed,
    })
}

/// What the owner wrote for this run, what joined it, and a little from before.
async fn owner_words(run: &Run) -> laravel::Result<OwnerWords> {
    let recent = Run::query()
        .filter(Run::nano_id.eq(run.nano_id))
        .filter(Run::prompt_saved.eq(true))
        .order_by(Run::id.desc())
        .limit(50)
        .get()
        .await?;
    let since = Timestamp::from(laravel::now() - EARLIER_FOR);
    let mut words = OwnerWords::default();

    for other in recent.into_iter().filter(|other| other.trigger.is_owner()) {
        let joined = other.id > run.id && other.status == RunStatus::Steered;

        if other.id == run.id || joined {
            words.now.push(other.prompt);
        } else if other.id < run.id && other.created_at >= since && words.earlier.len() < EARLIER_MESSAGES {
            words.earlier.push(other.prompt);
        }
    }

    words.now.reverse();
    words.earlier.reverse();

    Ok(words)
}

/// The memory entry a call would change, as the nano last saw it.
async fn entry(shown: &Shown, call: &PendingApproval) -> laravel::Result<Option<Entry>> {
    if Declared::of(&call.tool).reach != Reach::Lasts(Lasting::Memory) {
        return Ok(None);
    }

    let Some((id, text)) = call.arguments["id"]
        .as_u64()
        .and_then(|id| shown.get(id).ok().map(|text| (id, text)))
    else {
        return Ok(None);
    };

    let shared = Memory::find(id).await?.is_some_and(|memory| memory.nano_id.is_none());

    Ok(Some(Entry { id, text, shared }))
}

/// Turn the owner's answer into one for each waiting call. It covers only what they were shown, and
/// a rule they've added since still counts.
pub async fn resolve(
    nano: &Nano,
    approved: bool,
    reviewed: Option<&[Reviewed]>,
    pending: &[PendingApproval],
    gate: &Gate,
    offers: impl Fn(&str) -> bool,
) -> laravel::Result<Decisions> {
    let standing = gate.refresh(nano).await?;

    Ok(pending.iter().fold(Decisions::new(), |decisions, call| {
        let decision = answer(&standing, approved, reviewed, call, offers(&call.tool));

        decisions.with(&call.id, decision)
    }))
}

fn answer(
    standing: &Standing,
    approved: bool,
    reviewed: Option<&[Reviewed]>,
    call: &PendingApproval,
    offered: bool,
) -> Decision {
    // Runs that already waited before calls were checked have nothing here...
    let finding = match reviewed.map(|reviewed| reviewed.iter().find(|item| item.call == call.id)) {
        None => Finding::Asked(None),
        Some(Some(item)) if item.tool == call.tool && item.arguments == call.arguments => item.finding.clone(),
        Some(_) => return Decision::reject("This isn't what your owner was asked about. Try it again."),
    };
    let verdict = standing.decide(&call.tool, &call.arguments);

    match (verdict, finding) {
        (Verdict::Refuse(reason), _) | (_, Finding::Refused(reason)) => Decision::reject(reason),
        (_, Finding::Asked(_)) if !approved => Decision::reject("Your owner said no to this."),
        // A setting may have taken the tool away while the call waited, and then it can't run...
        _ if !offered => Decision::reject("You don't have this tool any more."),
        (Verdict::Ask, Finding::Passed) => Decision::reject("Your owner wants to be asked about this. Try it again."),
        _ => Decision::approve(),
    }
}

/// One call the owner has to answer, as the page shows it.
#[derive(Serialize)]
pub struct Question {
    pub id: String,
    tool: String,
    arguments: Value,
    /// Why this one needs them, if there's more to say than that.
    reason: Option<String>,
    /// The memory entry it changes.
    entry: Option<Entry>,
}

/// The waiting calls the owner has to answer. The others are settled already.
pub fn questions(run: &Run, pending: Vec<PendingApproval>) -> Vec<Question> {
    pending
        .into_iter()
        .filter_map(|call| {
            let item = match &run.review {
                Some(reviewed) => Some(reviewed.iter().find(|item| item.call == call.id && needs_owner(item))?),
                None => None,
            };

            Some(Question {
                reason: item.and_then(|item| match &item.finding {
                    Finding::Asked(reason) => reason.clone(),
                    _ => None,
                }),
                entry: item.and_then(|item| item.entry.clone()),
                id: call.id,
                tool: call.tool,
                arguments: call.arguments,
            })
        })
        .collect()
}

/// A rule someone could save, such as the one behind "Always allow".
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Offer {
    pub kind: RuleKind,
    pub value: String,
}

/// The rule that would answer all of these from now on, if there's a single one.
pub fn offer(questions: &[Question]) -> Option<Offer> {
    let mut offers = questions
        .iter()
        .map(|question| Declared::of(&question.tool).lasting_yes(&question.tool, &question.arguments));
    let first = offers.next()??;

    offers.all(|offer| offer.as_ref() == Some(&first)).then_some(Offer {
        kind: first.0,
        value: first.1,
    })
}

/// Everything someone's nanos may always do, or never.
pub async fn rules(user_id: u64) -> laravel::Result<Vec<ApprovalRule>> {
    ApprovalRule::query()
        .filter(ApprovalRule::user_id.eq(user_id))
        .order_by(ApprovalRule::id.asc())
        .get()
        .await
}

/// Always allow something from now on. A rule that's there already stays, because it may be a block.
pub async fn always_allow(user_id: u64, offer: Offer) -> laravel::Result<()> {
    ApprovalRule::first_or_create(
        ApprovalRule::user_id.eq(user_id)
            & ApprovalRule::kind.eq(offer.kind)
            & ApprovalRule::value.eq(offer.value.as_str()),
        create!(ApprovalRule {
            effect: Effect::Allow,
            ..
        }),
    )
    .await?;

    Ok(())
}

/// Save what someone decided about a tool or a site, in place of what they decided before.
pub async fn set_rule(user_id: u64, kind: RuleKind, value: &str, effect: Effect) -> laravel::Result<()> {
    ApprovalRule::update_or_create(
        ApprovalRule::user_id.eq(user_id) & ApprovalRule::kind.eq(kind) & ApprovalRule::value.eq(value),
        create!(ApprovalRule { effect: effect, .. }),
    )
    .await?;

    Ok(())
}
