use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use laravel::ai::{Decision, Decisions, PendingApproval, ToolContext};
use laravel::db;
use laravel::model::create;
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::Value;

use crate::actions::history;
use crate::actions::transcripts::Transcript;
use crate::actions::uploads;
use crate::actions::waiting::{self, Elsewhere};
use crate::ai::memory::Shown;
use crate::ai::reviewer::{self, Action, OwnerWords};
use crate::ai::{ChosenModel, RunFailure};
use crate::models::{
    ApprovalMode, ApprovalRule, Effect, Entry, Finding, Memory, Nano, Reviewed, RuleKind, Run, RunStatus, Trigger, User,
};
use crate::services::approvals::{Declared, Lasting, Reach, Rule, Site, Standing, UNDER, Verdict};
use crate::services::sandbox::UNTRUSTED;

/// How many of the owner's earlier messages the checking model reads, and how old they may be.
const EARLIER_MESSAGES: usize = 3;
const EARLIER_FOR: Duration = Duration::from_secs(2 * 60 * 60);

/// What a run knows about asking, kept up to date before every step and shared by its agents.
#[derive(Clone, Default)]
pub struct Gate {
    standing: Arc<Mutex<Option<Standing>>>,
    /// Who said yes to a call that waited, by its ID, until it runs.
    yes: Arc<Mutex<HashMap<String, Yes>>>,
    /// Where its owner said yes to going. What a rule or the checking model let through doesn't count,
    /// because the rules may change while it works.
    visited: Arc<Mutex<HashSet<Site>>>,
    run_id: Option<u64>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Yes {
    Owner,
    Model,
}

impl Gate {
    pub fn of(run: &Run) -> Self {
        Self {
            run_id: Some(run.id),
            ..Self::default()
        }
    }

    /// Read the rules again, and whether outside content has come in.
    pub async fn refresh(&self, nano: &Nano) -> laravel::Result<Standing> {
        let mut now = standing(nano).await?;
        let mut kept = self.standing.lock().unwrap_or_else(PoisonError::into_inner);

        // Within one run it never goes back, however much comes after it...
        now.outside |= kept.as_ref().is_some_and(|kept| kept.outside);
        *kept = Some(now.clone());

        Ok(now)
    }

    /// Get ready for a new step. Some providers use an ID again, so no yes may outlast its own step.
    pub async fn next_step(&self, nano: &Nano) -> laravel::Result<()> {
        self.yes.lock().unwrap_or_else(PoisonError::into_inner).clear();
        self.refresh(nano).await?;

        Ok(())
    }

    /// The last check, as a tool starts. The calls before it in its step may have taken a while, and
    /// its owner may have changed something since. Returns whether the owner said yes to exactly this.
    pub async fn check(&self, nano: &Nano, call: &ToolContext, tool: &str, arguments: &Value) -> laravel::Result<bool> {
        let verdict = self.refresh(nano).await?.decide(tool, arguments);
        let yes = self
            .yes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&call.tool_call_id);

        match (verdict, yes) {
            (Verdict::Refuse(reason), _) => Err(laravel::abort_with(403, reason)),
            (_, Some(Yes::Owner)) => {
                self.visited
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .extend(Declared::of(tool).site(arguments));

                Ok(true)
            }
            (Verdict::Allow, _) | (Verdict::Review, Some(Yes::Model)) => Ok(false),
            (Verdict::Ask | Verdict::Review, _) => Err(laravel::abort_with(403, ASK_AGAIN)),
        }
    }

    fn said_yes(&self, call: &str, finding: &Finding) {
        let yes = match finding {
            Finding::Asked(_) => Yes::Owner,
            Finding::Passed => Yes::Model,
            // The rules alone let it through...
            Finding::Allowed | Finding::Refused(_) => return,
        };

        self.yes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(call.to_owned(), yes);
    }

    /// Whether a call has to wait. Before anything is known, it does.
    pub fn holds(&self, tool: &str, arguments: &Value) -> bool {
        self.read(|standing| standing.decide(tool, arguments) != Verdict::Allow)
            .unwrap_or(true)
    }

    pub fn refuses_page(&self, address: &str) -> Option<String> {
        if let Some(reason) = self.read(|standing| standing.refuses_page(address)).flatten() {
            return Some(reason);
        }

        let site = self.read(|standing| standing.asks_before(address)).flatten()?;
        let visited = self.visited.lock().unwrap_or_else(PoisonError::into_inner);

        // Nobody was asked about this one, because a page led there...
        (!visited.contains(&site)).then(|| {
            format!(
                "The browser is on {site} now, and your owner wants to be asked before you read that. To ask, \
                 open it with open_page. Its address follows. {UNTRUSTED}\n\n{address}"
            )
        })
    }

    pub fn blocked_hosts(&self) -> Vec<String> {
        self.read(Standing::blocked_hosts).unwrap_or_default()
    }

    /// Whether outside content has come in. Pass it on with `runs::enqueue_carrying` whenever this
    /// nano's words start work somewhere else.
    pub fn has_outside(&self) -> bool {
        self.read(|standing| standing.outside).unwrap_or(true)
    }

    /// Whether what the nano saves now may be a stranger's words that nobody looks at.
    pub fn saves_unchecked(&self) -> bool {
        self.read(|standing| standing.outside && standing.mode == ApprovalMode::Never)
            .unwrap_or(true)
    }

    /// The nano was shown something from outside that its conversation won't say, so it's written
    /// down on the run.
    pub async fn saw_outside(&self) -> laravel::Result<()> {
        if let Some(run_id) = self.run_id {
            Run::query()
                .filter(Run::id.eq(run_id))
                .filter(Run::outside.eq(false) | Run::repeats_outside.eq(true))
                .update()
                .outside(true)
                .repeats_outside(false)
                .await?;
        }

        let mut standing = self.standing.lock().unwrap_or_else(PoisonError::into_inner);

        if let Some(standing) = standing.as_mut() {
            standing.outside = true;
        }

        Ok(())
    }

    /// Nothing before the rules are known.
    fn read<T>(&self, get: impl FnOnce(&Standing) -> T) -> Option<T> {
        let standing = self.standing.lock().unwrap_or_else(PoisonError::into_inner);

        standing.as_ref().map(get)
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
pub async fn has_outside_content(nano: &Nano) -> laravel::Result<bool> {
    outside_in(nano, &Transcript::load(nano).await?, None).await
}

/// The same, for the moment the nano wrote an earlier message.
pub async fn had_outside_content(nano: &Nano, message_id: u64, at: Timestamp) -> laravel::Result<bool> {
    // What the nano saw of its routines then is long gone, but the run that wrote it knows...
    let writer = Transcript::writer_of(nano, message_id).await?;
    let is_marked = match writer {
        Some(run_id) => Run::find(run_id).await?.is_some_and(|run| run.outside),
        None => false,
    };

    Ok(is_marked || outside_in(nano, &Transcript::until(nano, message_id).await?, Some(at)).await?)
}

async fn outside_in(nano: &Nano, transcript: &Transcript, until: Option<Timestamp>) -> laravel::Result<bool> {
    // The owner may have sent a file without having read it...
    Ok(transcript.brings_outside()
        || (until.is_none() && history::shows_outside(nano).await?)
        || !uploads::of_runs(transcript.run_ids()).await?.is_empty()
        || outside_runs(nano, transcript, until).exists().await?)
}

/// The same for the chat alone, without what routines did. Replies that are only marked because they
/// could see a routine's run don't count, or the two would keep marking each other.
pub async fn chat_brings_outside(nano: &Nano) -> laravel::Result<bool> {
    let chat = Transcript::load(nano).await?.only_chat();

    Ok(chat.brings_outside()
        || !uploads::of_runs(chat.run_ids()).await?.is_empty()
        || outside_runs(nano, &chat, None)
            .filter(Run::trigger.ne(Trigger::Routine))
            .filter(Run::repeats_outside.eq(false))
            .exists()
            .await?)
}

/// The runs that wrote part of this conversation and brought in something the messages don't show.
fn outside_runs(nano: &Nano, transcript: &Transcript, until: Option<Timestamp>) -> db::Builder<Run> {
    let active = Run::status.is_in([RunStatus::Running, RunStatus::Waiting]);
    // A routine's run counts for as long as the nano sees it, which `shows_outside` knows...
    let read = Run::prompt_saved.eq(true) & Run::trigger.ne(Trigger::Routine);
    let until = until.unwrap_or_else(|| Timestamp::from(laravel::now()));

    Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .filter(Run::outside.eq(true))
        .filter(Run::created_at.le(until))
        // Its row changed when it ended, so one from before the oldest message left nothing here...
        .filter(match transcript.reaches_back_to() {
            Some(oldest) => active | (read & Run::updated_at.ge(oldest)),
            None => active | read,
        })
}

/// What a nano hears about a call its owner turned down. The chat's `whyNotRun` in
/// `resources/js/lib/tools.ts` goes by how these start.
const TURNED_DOWN: &str = "Your owner said no to this.";
const TURNED_DOWN_BEFORE: &str = "Your owner already said no to this. Don't try it again unless they ask for it.";

/// Said when a nano asks for exactly what already waits, so a message can't get a second card for it.
const ALREADY_ASKED: &str =
    "Your owner has already been asked for exactly this, and hasn't answered yet. It runs if they say yes.";

const ASKED_TWICE: &str = "This also waits in another request. Each yes runs it once.";

const ASK_AGAIN: &str = "Your owner wants to be asked about this. Try it again.";

/// Said about every call in a step when some have no ID, or share one. An answer to one of those could
/// count for another.
const UNCLEAR: &str =
    "This didn't run, because the calls in this step couldn't be told apart. Try again, one call at a time.";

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
    let mut transcript = Transcript::load(nano).await?;

    if transcript.repair_call_ids().await? {
        return Ok(Settled::Resume(Decisions::reject_all(UNCLEAR)));
    }

    let pending = transcript.pending_approvals();
    let elsewhere = waiting::elsewhere(nano, run).await?;
    let standing = gate.refresh(nano).await?;
    let mut reviewed = Vec::with_capacity(pending.len());

    for call in pending {
        let entry = entry(shown, &call).await?;
        let finding = match standing.decide(&call.tool, &call.arguments) {
            Verdict::Allow => Finding::Allowed,
            Verdict::Refuse(reason) => Finding::Refused(reason),
            _ if transcript.was_refused(&call.tool, &call.arguments, TURNED_DOWN) => {
                Finding::Refused(TURNED_DOWN_BEFORE.into())
            }
            _ if same_call(&elsewhere, &call).any(|other| other.is_owners) => Finding::Refused(ALREADY_ASKED.into()),
            // A stranger may have got the nano to ask first. That can't keep the owner from being asked
            // for their own request, and it's no reason to let a message count as their yes either...
            _ if same_call(&elsewhere, &call).next().is_some() => Finding::Asked(Some(ASKED_TWICE.into())),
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

    // The owner may have changed their mind while the model was thinking...
    let standing = gate.refresh(nano).await?;

    for item in &mut reviewed {
        item.finding = again(standing.decide(&item.tool, &item.arguments), item.finding.clone());
    }

    if reviewed.iter().any(needs_owner) {
        return Ok(Settled::Waiting(reviewed));
    }

    Ok(Settled::Resume(reviewed.into_iter().fold(
        Decisions::new(),
        |decisions, item| {
            gate.said_yes(&item.call, &item.finding);
            let decision = match item.finding {
                Finding::Allowed | Finding::Passed => Decision::approve(),
                Finding::Refused(reason) => Decision::reject(reason),
                Finding::Asked(_) => Decision::reject("Your owner hasn't answered this."),
            };

            decisions.with(item.call, decision)
        },
    )))
}

fn same_call<'a>(elsewhere: &'a [Elsewhere], call: &'a PendingApproval) -> impl Iterator<Item = &'a Elsewhere> {
    elsewhere
        .iter()
        .filter(|other| other.call.tool == call.tool && other.call.arguments == call.arguments)
}

/// What still holds of a finding under the rules as they are now.
fn again(verdict: Verdict, finding: Finding) -> Finding {
    match (verdict, finding) {
        (Verdict::Refuse(reason), _) => Finding::Refused(reason),
        // Only the rules let it through, and now they don't...
        (Verdict::Ask, Finding::Allowed | Finding::Passed) | (Verdict::Review, Finding::Allowed) => {
            Finding::Asked(None)
        }
        (_, finding) => finding,
    }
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

/// What the owner wrote for this run, what they wrote since as far as the nano read it, and a little
/// from before. For a run of a routine, also what else there is to know about where its work comes
/// from.
async fn owner_words(run: &Run) -> laravel::Result<OwnerWords> {
    let recent = Run::query()
        .filter(Run::nano_id.eq(run.nano_id))
        .filter(Run::prompt_saved.eq(true))
        .order_by(Run::id.desc())
        .limit(50)
        .get()
        .await?;
    let since = Timestamp::from(laravel::now() - EARLIER_FOR);
    // Nobody looked at a marked one, so that's no reason to do anything...
    let is_vouched_for = run.trigger == Trigger::Routine && run.written_by_nano && !run.written_after_outside;
    let mut words = OwnerWords {
        noted: is_vouched_for.then(|| run.prompt.clone()),
        webhook: run.webhook_body.clone(),
        ..OwnerWords::default()
    };

    // What the owner wrote for a routine is what they ask of its run...
    let asks = |other: &Run| other.id == run.id && other.trigger == Trigger::Routine && !other.written_by_nano;

    for other in recent
        .into_iter()
        .filter(|other| other.trigger.is_owner() || asks(other))
    {
        // It may have waited while they wrote more. A routine keeps to its own task...
        let since_asked = other.id > run.id && (run.trigger.is_owner() || other.status == RunStatus::Steered);

        if other.id == run.id || since_asked {
            words.now.push(other.prompt);
        } else if other.created_at >= since && words.earlier.len() < EARLIER_MESSAGES {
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
/// a rule they've added since still counts. A no covers the whole step.
pub async fn resolve(
    nano: &Nano,
    approved: bool,
    reviewed: Option<&[Reviewed]>,
    pending: &[PendingApproval],
    gate: &Gate,
    offers: impl Fn(&str) -> bool,
) -> laravel::Result<Decisions> {
    // Runs that waited before this was checked...
    if Transcript::load(nano).await?.repair_call_ids().await? {
        return Ok(Decisions::reject_all(UNCLEAR));
    }

    let standing = gate.refresh(nano).await?;
    let asked = reviewed.and_then(|reviewed| reviewed.iter().find(|item| needs_owner(item)));
    let turned_down = asked.map_or("something", |item| item.tool.as_str());

    Ok(pending.iter().fold(Decisions::new(), |decisions, call| {
        let decision = match answer(&standing, approved, reviewed, call, offers(&call.tool)) {
            Decision::Approve if !approved => Decision::reject(format!(
                "Your owner said no to {turned_down} in the same step, so this didn't run either."
            )),
            Decision::Approve => {
                gate.said_yes(&call.id, &found(reviewed, call).unwrap_or(Finding::Allowed));
                Decision::approve()
            }
            decision => decision,
        };

        decisions.with(&call.id, decision)
    }))
}

/// What was found about a waiting call. Nothing if this isn't the call that was looked at.
fn found(reviewed: Option<&[Reviewed]>, call: &PendingApproval) -> Option<Finding> {
    // Runs that already waited before calls were checked have nothing here...
    let Some(reviewed) = reviewed else {
        return Some(Finding::Asked(None));
    };
    let item = reviewed.iter().find(|item| item.call == call.id)?;

    (item.tool == call.tool && item.arguments == call.arguments).then(|| item.finding.clone())
}

fn answer(
    standing: &Standing,
    approved: bool,
    reviewed: Option<&[Reviewed]>,
    call: &PendingApproval,
    offered: bool,
) -> Decision {
    let Some(finding) = found(reviewed, call) else {
        return Decision::reject("This isn't what your owner was asked about. Try it again.");
    };
    let verdict = standing.decide(&call.tool, &call.arguments);

    match (verdict, finding) {
        (Verdict::Refuse(reason), _) | (_, Finding::Refused(reason)) => Decision::reject(reason),
        (_, Finding::Asked(_)) if !approved => Decision::reject(TURNED_DOWN),
        // A setting may have taken the tool away while the call waited, and then it can't run...
        _ if !offered => Decision::reject("You don't have this tool any more."),
        (Verdict::Ask, Finding::Allowed | Finding::Passed) | (Verdict::Review, Finding::Allowed) => {
            Decision::reject(ASK_AGAIN)
        }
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

/// What someone decided for all their nanos.
pub async fn rules(user_id: u64) -> laravel::Result<Vec<ApprovalRule>> {
    ApprovalRule::query()
        .filter(ApprovalRule::user_id.eq(user_id))
        .order_by(ApprovalRule::id.asc())
        .get()
        .await
}

/// Always allow something from now on, even if a rule said to ask until now. A block stays, and so
/// does asking about the sites under this one.
pub async fn always_allow(user_id: u64, offer: Offer) -> laravel::Result<()> {
    let rule = ApprovalRule::user_id.eq(user_id)
        & ApprovalRule::kind.eq(offer.kind)
        & ApprovalRule::value.eq(offer.value.as_str());

    let asked = ApprovalRule::query()
        .filter(rule.clone())
        .filter(ApprovalRule::effect.eq(Effect::Ask))
        .update()
        .effect(Effect::Allow)
        .await?;

    // Nothing is under an IP address...
    if asked > 0 && offer.kind == RuleKind::Site && !Site::is_ip_address(&offer.value) {
        set_rule(user_id, offer.kind, &format!("{UNDER}{}", offer.value), Effect::Ask).await?;
    }

    ApprovalRule::first_or_create(
        rule,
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

/// Change what a rule does. Only an allowed site can have a port.
pub async fn change_rule(rule: ApprovalRule, effect: Effect) -> laravel::Result<()> {
    let value = match rule.kind {
        RuleKind::Site => Site::typed(rule.value.trim_start_matches(UNDER), effect).map(|site| site.to_string()),
        RuleKind::Tool => None,
    }
    .unwrap_or_else(|| rule.value.clone());

    db::transaction(async |_tx| {
        set_rule(rule.user_id, rule.kind, &value, effect).await?;

        if value != rule.value {
            ApprovalRule::query()
                .filter(ApprovalRule::id.eq(rule.id))
                .delete()
                .await?;
        }

        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_only_the_rules_allowed_needs_a_check_once_they_change() {
        let reason = || "blocked".to_owned();

        for (verdict, finding, now) in [
            (Verdict::Allow, Finding::Allowed, Finding::Allowed),
            (Verdict::Review, Finding::Allowed, Finding::Asked(None)),
            (Verdict::Ask, Finding::Allowed, Finding::Asked(None)),
            (Verdict::Review, Finding::Passed, Finding::Passed),
            (Verdict::Ask, Finding::Passed, Finding::Asked(None)),
            (Verdict::Allow, Finding::Asked(None), Finding::Asked(None)),
            (Verdict::Refuse(reason()), Finding::Passed, Finding::Refused(reason())),
        ] {
            assert_eq!(again(verdict, finding), now);
        }
    }

    #[test]
    fn an_answer_covers_no_call_the_rules_stopped_allowing() {
        let call: PendingApproval =
            serde_json::from_value(serde_json::json!({ "id": "a", "tool": "run_command", "arguments": {} }))
                .expect("a call");
        let reviewed = [Reviewed {
            call: call.id.clone(),
            tool: call.tool.clone(),
            arguments: call.arguments.clone(),
            finding: Finding::Allowed,
            entry: None,
        }];

        for (mode, approves) in [
            (ApprovalMode::Never, true),
            (ApprovalMode::Auto, false),
            (ApprovalMode::Ask, false),
        ] {
            let standing = Standing {
                mode,
                rules: Vec::new(),
                outside: false,
            };
            let decision = answer(&standing, true, Some(&reviewed), &call, true);

            assert_eq!(matches!(decision, Decision::Approve), approves, "{mode:?}");
        }
    }
}
