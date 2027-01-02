use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use laravel::ai::{Decision, Decisions, Message, PendingApproval, Role, ToolContext};
use laravel::db;
use laravel::model::create;
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::{Value, json};

use crate::actions::audit::calls::Call;
use crate::actions::goals;
use crate::actions::history;
use crate::actions::list_changes::Fields;
use crate::actions::payments::{Agreed, SecurityCodes};
use crate::actions::skills::{self, Contents, read_name};
use crate::actions::transcripts::{self, Transcript};
use crate::actions::waiting::{self, Elsewhere, Moved};
use crate::actions::{
    audit, coding_sessions, connections, delegation, edited_calls, guests, keychain, list_changes, managing,
    nano_choices, own_commands, pages, payments, people, questions, spaces, tailnets, unread_tools, uploads, web_pages,
    web_search, workplaces,
};
use crate::ai::memory::Shown;
use crate::ai::reviewer::{self, Action, Checked, OwnerWords};
use crate::ai::{ChosenModel, Remedy, RunFailure};
use crate::models::{
    self, About, ApprovalMode, ApprovalRule, AskedComputer, AskedWorkplace, ChatId, CheckResult, Did, Effect, Entry,
    Finding, ListChange, McpTool, Memory, Nano, NanoChange, Person, Review, Reviewed, RuleKind, Run, SavedLogin,
    SkillBefore, ToolRule, Trigger, User, YesToList,
};
use crate::services::approvals::{
    CHECKS_ALONE, Connected, Declared, Lasting, Reach, Rule, Site, Standing, UNDER, UsableLogin, Verdict, Versions,
    is_connected, records_changed, sets_check,
};
use crate::services::mcp::forms::{Form, Inquiry, Reply};
use crate::services::own_sites;
use crate::services::sandbox::{OpenPage, PageMark, Sandbox, UNTRUSTED};

/// How many of the owner's earlier messages the checking model reads, and how old they may be.
const EARLIER_MESSAGES: usize = 3;
/// The same when it looks back at all of the chat.
const LOOKED_BACK_AT: usize = 20;
const EARLIER_FOR: Duration = Duration::from_secs(2 * 60 * 60);

/// What a run knows about asking, kept up to date before every step and shared by its agents.
#[derive(Clone)]
pub struct Gate {
    /// Whose rules and connections count.
    person: Person,
    standing: Arc<Mutex<Option<Standing>>>,
    /// Who said yes to a call that waited, by its ID, until it runs.
    yes: Arc<Mutex<HashMap<String, Yes>>>,
    /// The fields of the list that such a call was about, as whoever said yes saw them.
    fields: Arc<Mutex<HashMap<String, Fields>>>,
    /// What such a call would do to another nano, as whoever said yes saw it.
    changes: Arc<Mutex<HashMap<String, NanoChange>>>,
    /// The calls in which its owner changed something before they said yes.
    edited: Arc<Mutex<HashSet<String>>>,
    /// The computer of its owner's own that such a call was for, as whoever said yes saw it.
    computers: Arc<Mutex<HashMap<String, AskedComputer>>>,
    /// The payment its owner said yes to.
    agreed: Arc<Mutex<HashMap<String, Agreed>>>,
    /// What servers want to know before they go on with a call, by its ID, until its owner is asked.
    inquiries: Arc<Mutex<HashMap<String, Inquiry>>>,
    /// What its owner answered to that, until the call uses it.
    replies: Arc<Mutex<HashMap<String, Reply>>>,
    /// Whether the run stopped between two steps to ask that.
    pauses: Arc<AtomicBool>,
    /// The connected tools the model was told about when the run started.
    told: Arc<OnceLock<Versions>>,
    /// Where its owner said yes to going. What a rule or the checking model let through doesn't count,
    /// because the rules may change while it works.
    visited: Arc<Mutex<HashSet<Site>>>,
    run_id: Option<u64>,
    /// Whether it's a subagent's, which can't ask anyone.
    apart: bool,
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
            ..Self::new(run)
        }
    }

    /// For a subagent, which can't ask.
    pub fn apart(&self) -> Self {
        Self {
            run_id: self.run_id,
            apart: true,
            ..Self::new(self.person)
        }
    }

    /// For work that isn't a saved run.
    pub fn new(person: impl Into<Person>) -> Self {
        Self {
            person: person.into(),
            standing: Arc::default(),
            yes: Arc::default(),
            fields: Arc::default(),
            changes: Arc::default(),
            edited: Arc::default(),
            computers: Arc::default(),
            agreed: Arc::default(),
            inquiries: Arc::default(),
            replies: Arc::default(),
            pauses: Arc::default(),
            visited: Arc::default(),
            told: Arc::default(),
            run_id: None,
            apart: false,
        }
    }

    /// Who the nano works for.
    pub fn person(&self) -> Person {
        self.person
    }

    /// The run it works in, if that's a saved one.
    pub fn run_id(&self) -> Option<u64> {
        self.run_id
    }

    /// Read the rules again, and whether outside content has come in.
    pub async fn refresh(&self, nano: &Nano) -> laravel::Result<Standing> {
        let mut now = standing(nano, self.person, self.run_id).await?;
        let mut kept = self.standing.lock().unwrap_or_else(PoisonError::into_inner);

        // Within one run it never goes back, however much comes after it...
        now.outside |= kept.as_ref().is_some_and(|kept| kept.outside);
        now.others |= kept.as_ref().is_some_and(|kept| kept.others);

        if let Some(told) = self.told.get() {
            for (name, tool) in &mut now.connected {
                tool.is_news = told.get(name) != Some(&tool.version());
            }
        }

        *kept = Some(now.clone());

        Ok(now)
    }

    /// Get ready for a new step. Some providers use an ID again, so no yes may outlast its own step.
    pub async fn next_step(&self, nano: &Nano) -> laravel::Result<()> {
        self.yes.lock().unwrap_or_else(PoisonError::into_inner).clear();
        self.fields.lock().unwrap_or_else(PoisonError::into_inner).clear();
        self.changes.lock().unwrap_or_else(PoisonError::into_inner).clear();
        self.edited.lock().unwrap_or_else(PoisonError::into_inner).clear();
        self.computers.lock().unwrap_or_else(PoisonError::into_inner).clear();
        self.agreed.lock().unwrap_or_else(PoisonError::into_inner).clear();
        self.replies.lock().unwrap_or_else(PoisonError::into_inner).clear();
        self.refresh(nano).await?;

        Ok(())
    }

    /// The last check, as a tool starts. The calls before it in its step may have taken a while, and
    /// its owner may have changed something since. Returns whether the owner said yes to exactly this.
    pub async fn check(&self, nano: &Nano, call: &ToolContext, tool: &str, arguments: &Value) -> laravel::Result<bool> {
        let changed = records_changed(tool, arguments);
        // Before the look at how many there are, or nanos that work side by side could each miss the other's...
        self.count_changed(changed).await?;
        let checked = self.may_start(nano, call, tool, arguments, changed).await;

        if checked.is_err() {
            self.uncount_changed(changed).await?;
        }

        checked
    }

    async fn may_start(
        &self,
        nano: &Nano,
        call: &ToolContext,
        tool: &str,
        arguments: &Value,
        counted: u64,
    ) -> laravel::Result<bool> {
        let mut standing = self.refresh(nano).await?;
        standing.changed = standing.changed.saturating_sub(counted);
        let verdict = standing.decide(tool, arguments);
        let yes = self
            .yes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&call.tool_call_id);

        let call_of = Call {
            tool,
            arguments,
            apart: self.apart,
        };
        let log =
            async |decision| audit::calls::log(nano, self.run_id, self.person, &standing, &call_of, decision).await;

        let (owner_said_yes, decision) = match (verdict, yes) {
            (Verdict::Refuse(reason), _) => {
                log(audit::calls::refused_by(&standing, tool, arguments)).await?;

                return Err(laravel::abort_with(403, reason));
            }
            (_, Some(Yes::Owner)) => {
                self.visited
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .extend(Declared::of(tool).site(arguments));

                (true, models::Decision::Person)
            }
            (Verdict::Allow, _) => (false, audit::calls::allowed_by(&standing, tool, arguments)),
            (Verdict::Review, Some(Yes::Model)) => (false, models::Decision::Model),
            (Verdict::Ask | Verdict::Review, _) => {
                log(models::Decision::Refused).await?;

                return Err(laravel::abort_with(
                    403,
                    if self.apart { NOBODY_TO_ASK } else { ASK_AGAIN },
                ));
            }
        };

        let is_edited = self
            .edited
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(&call.tool_call_id);

        if is_edited {
            transcripts::edited(nano, &call.tool_call_id, arguments).await?;
        }

        // Before it runs, so nothing runs that isn't in there...
        log(decision).await?;

        // If the server stops now, only this says that it began...
        transcripts::started(nano, &call.tool_call_id).await?;

        Ok(owner_said_yes)
    }

    /// Write down a call that never got to start.
    async fn log_refused(
        &self,
        nano: &Nano,
        standing: &Standing,
        tool: &str,
        arguments: &Value,
        decision: models::Decision,
    ) -> laravel::Result<()> {
        let call = Call {
            tool,
            arguments,
            apart: self.apart,
        };

        audit::calls::log(nano, self.run_id, self.person, standing, &call, decision).await
    }

    /// Write down the calls that nobody answered in time.
    pub async fn log_unanswered<'a>(
        &self,
        nano: &Nano,
        calls: impl Iterator<Item = (&'a str, &'a Value)>,
    ) -> laravel::Result<()> {
        let standing = self.refresh(nano).await?;

        for (tool, arguments) in calls {
            // What's blocked wouldn't have run with a yes either...
            let decision = match standing.decide(tool, arguments) {
                Verdict::Refuse(_) => audit::calls::refused_by(&standing, tool, arguments),
                _ => models::Decision::Unanswered,
            };
            self.log_refused(nano, &standing, tool, arguments, decision).await?;
        }

        Ok(())
    }

    /// Add to the records its run changed or deleted.
    async fn count_changed(&self, records: u64) -> laravel::Result<()> {
        if let Some(run_id) = self.run_id.filter(|_| records > 0) {
            // Without the time it changed, which says how far back its words reach...
            db::query!("UPDATE runs SET changed_records = changed_records + {records} WHERE id = {run_id}")
                .update()
                .await?;
        }

        Ok(())
    }

    /// Take them off again, when a call that was let through changed nothing.
    pub async fn uncount_changed(&self, records: u64) -> laravel::Result<()> {
        if let Some(run_id) = self.run_id.filter(|_| records > 0) {
            db::query!("UPDATE runs SET changed_records = MAX(0, changed_records - {records}) WHERE id = {run_id}")
                .update()
                .await?;
        }

        Ok(())
    }

    /// Hold the run to the connected tools as the model was told about them. The `unread` ones, which
    /// their owner hasn't looked at, bring in outside content until they do.
    pub async fn tell_about(&self, nano: &Nano, tools: Versions, unread: Vec<&McpTool>) -> laravel::Result<()> {
        let _ = self.told.set(tools);

        match self.run_id {
            Some(run_id) => unread_tools::tell(nano, run_id, &unread).await,
            None => Ok(()),
        }
    }

    /// What the owner said yes to paying, with that call. It can be had once.
    pub fn agreed_to(&self, call: &str) -> Option<Agreed> {
        let mut agreed = self.agreed.lock().unwrap_or_else(PoisonError::into_inner);

        agreed.remove(call)
    }

    /// Keep what a server wants to know before it goes on with a call. Returns whether anyone can be asked.
    pub fn asks_owner(&self, call: &str, inquiry: Inquiry) -> bool {
        if self.apart || self.run_id.is_none() {
            return false;
        }

        let mut inquiries = self.inquiries.lock().unwrap_or_else(PoisonError::into_inner);
        inquiries.insert(call.to_owned(), inquiry);

        true
    }

    /// Whether the run has to stop before its next step, because a server asked something in the last one. An
    /// answer about a call that shares its ID could count for another, so nobody is asked about those.
    pub fn has_to_pause(&self, messages: &[Message]) -> bool {
        let last = messages.iter().rfind(|message| message.role == Role::Assistant);
        let is_alone = |id: &str| {
            let calls = last.into_iter().flat_map(Message::tool_calls);

            calls.filter(|call| call.id == id).count() == 1
        };
        let mut inquiries = self.inquiries.lock().unwrap_or_else(PoisonError::into_inner);
        inquiries.retain(|id, _| is_alone(id));
        let has_to = !inquiries.is_empty();
        self.pauses.store(has_to, Ordering::Relaxed);

        has_to
    }

    /// Whether that's why it stopped. True once.
    pub fn has_paused(&self) -> bool {
        self.pauses.swap(false, Ordering::Relaxed)
    }

    /// The calls whose servers asked something in the last step.
    pub fn asked_about(&self) -> Vec<String> {
        let inquiries = self.inquiries.lock().unwrap_or_else(PoisonError::into_inner);

        inquiries.keys().cloned().collect()
    }

    /// What its owner answered to what a server asked about a call. It can be had once.
    pub fn reply_to(&self, call: &str) -> Option<Reply> {
        let mut replies = self.replies.lock().unwrap_or_else(PoisonError::into_inner);

        replies.remove(call)
    }

    /// The fields of a list as they were on the card that a call is from. Nothing if nobody had to say yes.
    pub fn fields_shown(&self, call: &str) -> Fields {
        let mut fields = self.fields.lock().unwrap_or_else(PoisonError::into_inner);

        fields.remove(call).unwrap_or_default()
    }

    /// What a call would do to another nano, as it was on the card or as the checking model saw it. Nothing
    /// if nobody had to say yes.
    pub fn change_shown(&self, call: &str) -> Option<NanoChange> {
        let mut changes = self.changes.lock().unwrap_or_else(PoisonError::into_inner);

        changes.remove(call)
    }

    /// The computer that a command is for, as it was on the card or as the checking model saw it.
    pub fn computer_shown(&self, call: &str) -> Option<AskedComputer> {
        let mut computers = self.computers.lock().unwrap_or_else(PoisonError::into_inner);

        computers.remove(call)
    }

    /// Whether its owner changed a call on the card, so it isn't what the nano wrote any more.
    pub fn was_edited(&self, call: &str) -> bool {
        let mut edited = self.edited.lock().unwrap_or_else(PoisonError::into_inner);

        edited.remove(call)
    }

    fn said_yes(
        &self,
        call: &str,
        finding: &Finding,
        list: Option<&ListChange>,
        nano: Option<&NanoChange>,
        computer: Option<&AskedComputer>,
    ) {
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

        if let Some(list) = list {
            self.fields
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(call.to_owned(), list.fields.clone());
        }

        if let Some(nano) = nano {
            self.changes
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(call.to_owned(), nano.clone());
        }

        if let Some(computer) = computer {
            self.computers
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(call.to_owned(), computer.clone());
        }
    }

    /// Whether a call has to wait. Before anything is known, it does.
    pub fn holds(&self, tool: &str, arguments: &Value) -> bool {
        self.read(|standing| standing.decide(tool, arguments) != Verdict::Allow)
            .unwrap_or(true)
    }

    /// Whether someone has to answer before a call, or it isn't allowed. On Auto, the checking model answers.
    pub fn needs_a_yes(&self, tool: &str, arguments: &Value) -> bool {
        self.read(|standing| matches!(standing.decide(tool, arguments), Verdict::Ask | Verdict::Refuse(_)))
            .unwrap_or(true)
    }

    /// Whether a call isn't allowed, whoever says yes. Before anything is known, it isn't.
    pub fn refuses(&self, tool: &str, arguments: &Value) -> bool {
        self.read(|standing| matches!(standing.decide(tool, arguments), Verdict::Refuse(_)))
            .unwrap_or(true)
    }

    pub fn refuses_page(&self, address: &str) -> Option<String> {
        if let Some(reason) = self.read(|standing| standing.refuses_page(address)).flatten() {
            return Some(reason);
        }

        self.not_asked_about(address).map(|site| {
            format!(
                "The browser is on {site} now, and your owner wants to be asked before you read that. To ask, \
                 open it with open_page. Its address follows. {UNTRUSTED}\n\n{address}"
            )
        })
    }

    /// Whether its owner blocked the site at an address.
    pub fn blocks(&self, address: &str) -> bool {
        self.read(|standing| standing.refuses_page(address)).flatten().is_some()
    }

    /// Like `refuses_page`, for what's fetched without the browser.
    pub fn refuses_address(&self, address: &str) -> Option<String> {
        if let Some(reason) = self.read(|standing| standing.refuses_page(address)).flatten() {
            return Some(reason);
        }

        self.not_asked_about(address).map(|site| {
            format!(
                "That address leads to {site}, and your owner wants to be asked before you go there. To ask, \
                 use the same tool with that address. It follows. {UNTRUSTED}\n\n{address}"
            )
        })
    }

    /// Like `refuses_address`, for a link that an app sent. It may let someone in, so it isn't repeated, and where it
    /// sends on to can't be asked for by itself.
    pub fn refuses_link(&self, address: &str) -> Option<String> {
        if let Some(reason) = self.read(|standing| standing.refuses_page(address)).flatten() {
            return Some(reason);
        }

        self.not_asked_about(address).map(|site| {
            format!(
                "That link leads on to {site}, and your owner wants to be asked before you go there. So the file \
                 wasn't saved. Tell them, because they can change that rule in Settings, under Approvals."
            )
        })
    }

    /// The site at an address, if its owner wants to be asked and nobody did, because a page led there.
    fn not_asked_about(&self, address: &str) -> Option<Site> {
        let site = self.read(|standing| standing.asks_before(address)).flatten()?;
        let visited = self.visited.lock().unwrap_or_else(PoisonError::into_inner);

        (!visited.contains(&site)).then_some(site)
    }

    pub fn blocked_hosts(&self) -> Vec<String> {
        self.read(Standing::blocked_hosts).unwrap_or_default()
    }

    /// When it checks with its owner. That may be more often than its own setting says.
    pub fn mode(&self) -> ApprovalMode {
        self.read(|standing| standing.mode).unwrap_or(ApprovalMode::Ask)
    }

    /// Whether outside content has come in.
    pub fn has_outside(&self) -> bool {
        self.read(|standing| standing.outside).unwrap_or(true)
    }

    /// The nano was shown something from outside that its conversation won't say, so it's written
    /// down on the run.
    pub async fn saw_outside(&self) -> laravel::Result<()> {
        if let Some(run_id) = self.run_id {
            Run::query()
                .filter(Run::id.eq(run_id))
                .filter(Run::outside.eq(false) | Run::repeats_outside.eq(true) | !Run::outside_at.is_null())
                .update()
                .outside(true)
                .repeats_outside(false)
                .outside_at(None::<Timestamp>)
                .await?;
        }

        let mut standing = self.standing.lock().unwrap_or_else(PoisonError::into_inner);

        if let Some(standing) = standing.as_mut() {
            standing.outside = true;
        }

        Ok(())
    }

    /// It read what these runs said, which may repeat what tools say that nobody looked at.
    pub async fn heard_from(&self, runs: &[u64]) -> laravel::Result<()> {
        let Some(run_id) = self.run_id.filter(|_| !runs.is_empty()) else {
            return Ok(());
        };

        unread_tools::carry_over(&Run::find_or_fail(run_id).await?, runs).await
    }

    /// Nothing before the rules are known.
    fn read<T>(&self, get: impl FnOnce(&Standing) -> T) -> Option<T> {
        let standing = self.standing.lock().unwrap_or_else(PoisonError::into_inner);

        standing.as_ref().map(get)
    }
}

/// When a nano checks with the person it works for. What it does for other nanos goes by whichever of
/// them asks more often, or anyone could get around their own setting by asking one with more freedom.
pub async fn mode(nano: &Nano, person: Person, run: Option<&Run>) -> laravel::Result<ApprovalMode> {
    let mut mode = own_mode(nano, person).await?;

    if let Some(run) = run {
        if let Some(on_behalf) = delegation::on_behalf(run).await? {
            mode = mode.stricter(on_behalf.mode);
        }

        if came_unproven(run).await? {
            mode = mode.stricter(ApprovalMode::Auto);
        }
    }

    Ok(mode)
}

/// Whether a mail or a text message set this off, through however many nanos. Someone always looks at what a
/// nano does then, because whoever gets into a mail account or fakes a number isn't signed in here.
pub async fn came_unproven(run: &Run) -> laravel::Result<bool> {
    if run.trigger.is_unproven() || run.chain.is_empty() {
        return Ok(run.trigger.is_unproven());
    }

    Run::query()
        .filter(Run::chain.eq(run.chain.as_str()))
        .filter(Run::trigger.is_in([Trigger::Mail, Trigger::Inbox, Trigger::Sms]))
        .exists()
        .await
}

/// The mode this person chose for a nano, or else for all of theirs.
pub async fn own_mode(nano: &Nano, person: Person) -> laravel::Result<ApprovalMode> {
    match nano_choices::of(nano, person).await?.approval_mode {
        Some(mode) => Ok(mode),
        None => Ok(User::find_or_fail(person.id()).await?.approval_mode),
    }
}

/// The hosts a nano's browser may not reach, for when this person uses it themselves.
pub async fn blocked_hosts(nano: &Nano, person: impl Into<Person>) -> laravel::Result<Vec<String>> {
    Ok(standing(nano, person.into(), None).await?.blocked_hosts())
}

/// What applies to a nano now, in the chat it's loaded for, when it works for this person. The settings
/// may have changed since then.
async fn standing(nano: &Nano, person: Person, run_id: Option<u64>) -> laravel::Result<Standing> {
    let nano = Nano {
        conversation_id: nano.conversation_id.clone(),
        ..Nano::find_or_fail(nano.id).await?
    };

    // They may have left, or been removed, since the last step...
    if spaces::role(person, nano.space_id).await?.is_none() {
        return Err(RunFailure::no_longer_here().into());
    }

    let transcript = Transcript::load(&nano).await?;
    let others = people::others_wrote(&nano, person, &transcript).await?;
    let run = match run_id {
        Some(id) => Run::find(id).await?,
        None => None,
    };
    let payments = payments::paid(&nano, run.as_ref()).await?;

    Ok(Standing {
        mode: mode(&nano, person, run.as_ref()).await?,
        rules: rules(person)
            .await?
            .into_iter()
            .map(|rule| Rule {
                kind: rule.kind,
                value: rule.value,
                effect: rule.effect,
            })
            .collect(),
        outside: others || has_outside_content_in(&nano, &transcript).await?,
        others: others || spaces::has_been_shared(nano.space_id).await?,
        in_public: run.as_ref().is_some_and(|run| run.among_others),
        for_guest: run.as_ref().is_some_and(|run| run.guest_id.is_some()),
        with_guests: guests::open_in(nano.space_id).await?,
        connected: connected_tools(&nano, person, run.as_ref()).await?,
        // Its browser is everyone's here, so it could be signed in as any of them...
        own_sites: own_sites::of(&spaces::member_ids(nano.space_id).await?),
        awaits_takeover: waiting::has_takeover(&nano).await?,
        changed: match &run {
            Some(run) => records_changed_for(run).await?,
            None => 0,
        },
        yes_to_lists: match &run {
            Some(run) => list_changes::covered(run).await?,
            None => Vec::new(),
        },
        offline: laravel::resolve::<Sandbox>().await?.is_offline(),
        logins: keychain::usable(&nano, person)
            .await?
            .into_iter()
            .map(|login| {
                let usable = UsableLogin {
                    site: login.site,
                    // They just entered it for this...
                    asks: login.asks && run.as_ref().and_then(|run| run.given_login) != Some(login.id),
                };

                (login.id, usable)
            })
            .collect(),
        workplaces: workplaces::usable(&nano, person)
            .await?
            .into_iter()
            .map(|workplace| (workplace.name, workplace.asks))
            .collect(),
        computers: match &run {
            Some(run) => own_commands::whether_asked(&nano, run).await?,
            None => HashMap::new(),
        },
        payments,
    })
}

/// How many records the runs of one request have changed or deleted together.
async fn records_changed_for(run: &Run) -> laravel::Result<u64> {
    let (id, chain) = (run.id, run.chain.as_str());
    let counts: Vec<u32> = Run::query()
        .filter(db::raw!("(runs.id = {id} OR {chain} <> '' AND runs.chain = {chain})"))
        .filter(Run::changed_records.gt(0_u32))
        .pluck(Run::changed_records)
        .await?;

    Ok(counts.into_iter().map(u64::from).sum())
}

/// The connected tools a nano has for a run, with whom it would lend them to.
async fn connected_tools(
    nano: &Nano,
    person: Person,
    run: Option<&Run>,
) -> laravel::Result<HashMap<String, Connected>> {
    let mut connected = connections::connected_tools(nano, person).await?;

    // Most nanos have none...
    if let Some(run) = run
        && !connected.is_empty()
        && let Some(Lent { to, own }) = lent(run, person).await?
    {
        for tool in connected.values_mut().filter(|tool| !own.contains(&tool.server_id)) {
            tool.lent_to = Some(to.clone());
        }
    }

    Ok(connected)
}

/// Whoever asked for a run's work first, and the connections they may use themselves.
pub struct Lent {
    to: String,
    pub own: HashSet<u64>,
}

pub async fn lent(run: &Run, person: Person) -> laravel::Result<Option<Lent>> {
    let Some(on_behalf) = delegation::on_behalf(run).await? else {
        return Ok(None);
    };
    let first = match on_behalf.nano_id {
        Some(id) => Nano::find(id).await?,
        None => None,
    };
    let own = match first {
        Some(first) => {
            let servers = connections::servers_for(&first, person).await?;

            servers.into_iter().map(|server| server.id).collect()
        }
        None => HashSet::new(),
    };

    Ok(Some(Lent {
        to: on_behalf.name,
        own,
    }))
}

/// Whether a stranger may have written anything the model is about to read. What someone else who
/// uses the nano wrote depends on who it works for, so `people::others_wrote` says that.
///
/// This is worked out from the saved conversation each time, so a restart can't lose it. It clears
/// only once outside content is out of the model's sight. The transcript covers twice as many
/// messages as the model gets, so by then the replies that were written while the model could
/// still see it are gone too.
pub async fn has_outside_content(nano: &Nano) -> laravel::Result<bool> {
    has_outside_content_in(nano, &Transcript::load(nano).await?).await
}

async fn has_outside_content_in(nano: &Nano, transcript: &Transcript) -> laravel::Result<bool> {
    Ok(outside_in(nano, transcript, None).await?
        || runs_in_sight(nano, transcript, None)
            .filter(db::raw!("EXISTS (SELECT 1 FROM unread_tools WHERE run_id = runs.id)"))
            .exists()
            .await?)
}

/// What a nano could see when it wrote something.
#[derive(Default)]
pub struct Sight {
    /// Whether something from outside was in it. That counts for good.
    pub outside: bool,
    /// The runs in it. What unread tools told them only counts until their owner looks at those, so
    /// pass it on with `unread_tools::carry_over`.
    pub runs: Vec<u64>,
}

/// What the nano could see when it wrote an earlier message.
pub async fn sight_of(nano: &Nano, message_id: u64, at: Timestamp) -> laravel::Result<Sight> {
    let transcript = Transcript::until(nano, message_id).await?;
    // What the nano saw of its routines then is long gone, but the run that wrote it knows...
    let writer = Transcript::writer_of(nano, message_id).await?;
    let is_marked = match writer {
        Some(run_id) => Run::find(run_id).await?.is_some_and(|run| run.outside),
        None => false,
    };
    let mut runs: Vec<_> = runs_in_sight(nano, &transcript, Some(at)).pluck(Run::id).await?;
    runs.extend(writer);

    Ok(Sight {
        outside: is_marked || outside_in(nano, &transcript, Some(at)).await?,
        runs,
    })
}

async fn outside_in(nano: &Nano, transcript: &Transcript, until: Option<Timestamp>) -> laravel::Result<bool> {
    // The owner may have sent a file without having read it...
    Ok(transcript.brings_outside()
        || (until.is_none() && history::shows_outside(nano).await?)
        || !uploads::of_runs(transcript.run_ids()).await?.is_empty()
        || outside_runs(nano, transcript, until).exists().await?)
}

/// The same for the chat alone, without what routines did and without tools nobody looked at, which
/// `unread_tools` passes on. Replies that are only marked because they could see a routine's run
/// don't count, or the two would keep marking each other.
///
/// Returns when the newest of it was first read.
pub async fn chat_outside_since(nano: &Nano) -> laravel::Result<Option<Timestamp>> {
    let chat = Transcript::load(nano).await?.only_chat();
    let files = uploads::of_runs(chat.run_ids()).await?;
    let runs = outside_runs(nano, &chat, None)
        .filter(Run::trigger.ne(Trigger::Routine))
        .filter(Run::repeats_outside.eq(false))
        .get()
        .await?;

    Ok(chat
        .outside_since()
        .into_iter()
        .chain(files.into_iter().map(|file| file.created_at))
        .chain(runs.iter().map(Run::outside_since))
        .max())
}

/// The runs of the chat that a routine's run can see, without other routines'.
pub async fn chat_runs(nano: &Nano) -> laravel::Result<Vec<u64>> {
    let chat = Transcript::load(nano).await?.only_chat();

    runs_in_sight(nano, &chat, None)
        .filter(Run::trigger.ne(Trigger::Routine))
        .pluck(Run::id)
        .await
}

/// The runs that wrote part of this conversation and brought in something the messages don't show.
fn outside_runs(nano: &Nano, transcript: &Transcript, until: Option<Timestamp>) -> db::Builder<Run> {
    runs_in_sight(nano, transcript, until).filter(Run::outside.eq(true))
}

pub fn runs_in_sight(nano: &Nano, transcript: &Transcript, until: Option<Timestamp>) -> db::Builder<Run> {
    let nano_id = nano.id;
    // Its row changed when it ended, so one from before the oldest message left nothing here...
    let oldest = transcript.reaches_back_to().unwrap_or(Timestamp::UNIX_EPOCH);
    let until = until.unwrap_or_else(|| Timestamp::from(laravel::now()));
    let runs = Run::query().filter(Run::created_at.le(until));

    let group_id = match transcript.chat() {
        ChatId::Nano(_) => None,
        ChatId::Group(id) => Some(id),
        chat @ (ChatId::Subagent(_) | ChatId::Guest(_)) => {
            return runs.filter(Run::in_conversation(chat)).filter(db::raw!(
                "(status IN ('running', 'waiting') OR prompt_saved AND updated_at >= {oldest})"
            ));
        }
    };

    // A routine's run counts for as long as the nano sees it, which `shows_outside` knows. Written as
    // two lists, because each has an index and a nano can have a very long past...
    runs.filter(Run::nanos_own()).filter(db::raw!(
        "runs.id IN (
            SELECT id FROM runs WHERE nano_id = {nano_id} AND group_id IS {group_id} AND guest_id IS NULL
            AND status IN ('running', 'waiting')
            UNION ALL
            SELECT id FROM runs WHERE nano_id = {nano_id} AND group_id IS {group_id} AND guest_id IS NULL
            AND trigger <> 'routine' AND prompt_saved AND updated_at >= {oldest}
        )"
    ))
}

/// What a nano hears about a call its owner turned down. The chat's `whyNotRun` in
/// `resources/js/lib/tools.ts` goes by how these start.
const TURNED_DOWN: &str = "Your owner said no to this.";
const TURNED_DOWN_BEFORE: &str = "Your owner already said no to this. Don't try it again unless they ask for it.";

/// Said when a nano asks for exactly what already waits, so a message can't get a second card for it.
const ALREADY_ASKED: &str =
    "Your owner has already been asked for exactly this, and hasn't answered yet. It runs if they say yes.";

/// Said before its owner enters a login that could never be typed.
const EXPOSED: &str = "This computer isn't on, or has an older image where commands can read what's typed in the browser. \
    So nothing can be signed in with a saved login there. Open the page first. If it still doesn't work, ask your owner \
    to sign in themselves, with request_takeover.";

const EXPOSED_CARD: &str = "This computer isn't on, or has an older image where commands can read what's typed in the \
    browser. So nothing can be paid there. Open the page first. If it still doesn't work, ask your owner to pay \
    themselves, with request_takeover.";

const ASKED_TWICE: &str = "This also waits in another request. Each yes runs it once.";
const CHANGED_MEANWHILE: &str =
    "This tool changed since you asked, so it wasn't used. Read its description again before you ask again.";

const ANOTHER_PAGE: &str = "The browser isn't on the same page as when you asked, or that page changed, so this \
                            wasn't done. Read the page again before you ask again.";

const ANOTHER_WORKPLACE: &str =
    "That workplace changed or is gone since you asked, so nothing was started. Ask again if it still fits.";

const ASK_AGAIN: &str = "Your owner wants to be asked about this. Try it again.";

const NOBODY_TO_ASK: &str =
    "Your owner wants to be asked about this, and a subagent can't ask. Leave it out, and say so in your answer.";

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
pub async fn settle(run: &Run, nano: &Nano, gate: &Gate, shown: &Shown) -> laravel::Result<Settled> {
    let mut inquiries = std::mem::take(&mut *gate.inquiries.lock().unwrap_or_else(PoisonError::into_inner));
    let mut transcript = Transcript::load(nano).await?;

    if transcript.repair_call_ids().await? {
        return Ok(Settled::Resume(Decisions::reject_all(UNCLEAR)));
    }

    let pending = transcript.pending_approvals();
    let is_alone = pending.len() == 1;
    let writers = people::writers(&transcript.every_run()).await?;
    let elsewhere = waiting::elsewhere(nano, run).await?;
    let standing = gate.refresh(nano).await?;
    let mut reviewed = Vec::with_capacity(pending.len());

    for call in pending {
        let entry = entry(shown, &call).await?;
        let same: Vec<_> = same_call(&elsewhere, &call, version(&standing, &call.tool)).collect();
        let verdict = standing.decide(&call.tool, &call.arguments);
        let skill = skill_before(nano, gate.person(), shown, &call, !matches!(verdict, Verdict::Allow)).await?;
        let list = match verdict {
            Verdict::Ask | Verdict::Review => {
                list_changes::of(nano.space_id, gate.person(), &standing, &call.tool, &call.arguments).await?
            }
            Verdict::Allow | Verdict::Refuse(_) => Ok(None),
        };
        let (list, why_not) = match list {
            Ok(list) => (list, None),
            Err(reason) => (None, Some(reason)),
        };
        let other = match verdict {
            Verdict::Ask | Verdict::Review => {
                managing::of(nano, run, standing.mode, &call.tool, &call.arguments).await?
            }
            Verdict::Allow | Verdict::Refuse(_) => Ok(None),
        };
        let (other, why_not) = match other {
            Ok(other) => (other, why_not),
            Err(reason) => (None, Some(reason)),
        };
        let why_not = match why_not {
            None if verdict == Verdict::Ask
                && matches!(Declared::of(&call.tool).reach, Reach::WantsLogin(_))
                && !keeps_browser_apart(nano).await =>
            {
                Some(EXPOSED.to_owned())
            }
            why_not => why_not,
        };
        let (payment, why_not) = match why_not {
            None if verdict == Verdict::Ask && Declared::pays(&call.tool) => {
                if keeps_browser_apart(nano).await {
                    let page = open_page(nano, gate).await;

                    match payments::ask(nano, gate.person(), &call.arguments, page.as_ref(), is_alone).await? {
                        Ok(payment) => (Some(payment), None),
                        Err(reason) => (None, Some(reason)),
                    }
                } else {
                    (None, Some(EXPOSED_CARD.to_owned()))
                }
            }
            why_not => (None, why_not),
        };
        let is_elsewhere = on_own_computer(&call.tool) && matches!(verdict, Verdict::Ask | Verdict::Review);
        let computer = if is_elsewhere {
            own_commands::shown_on_card(nano, gate.person(), &call.arguments).await?
        } else {
            None
        };
        let why_not = match why_not {
            None if is_elsewhere => own_commands::why_not(nano, gate.person(), &call.arguments).await?,
            why_not => why_not,
        };
        let for_owner = other.as_ref().and_then(|change| change.for_owner.clone());
        let inquiry = inquiries.remove(&call.id);
        let was_refused = || transcript.was_refused(&call.tool, &call.arguments, TURNED_DOWN, run.into(), &writers);
        let finding = match verdict {
            Verdict::Allow if inquiry.is_none() => Finding::Allowed,
            Verdict::Refuse(reason) => Finding::Refused(reason),
            _ if let Some(reason) = why_not => Finding::Refused(reason),
            _ if was_refused() => Finding::Refused(TURNED_DOWN_BEFORE.into()),
            // The call was let through already, and no model answers what the server wants to know...
            _ if inquiry.is_some() => Finding::Asked(None),
            Verdict::Allow => Finding::Allowed,
            _ if same.iter().any(|other| other.is_owners) => Finding::Refused(ALREADY_ASKED.into()),
            // A stranger may have got the nano to ask first. That can't keep the owner from being asked
            // for their own request, and it's no reason to let a message count as their yes either...
            _ if !same.is_empty() => Finding::Asked(Some(ASKED_TWICE.into())),
            Verdict::Ask => Finding::Asked(why_now(&standing, &call)),
            Verdict::Review if for_owner.is_some() => Finding::Asked(for_owner),
            Verdict::Review => {
                let on_tailnet = Declared::RUN_COMMANDS.contains(&call.tool.as_str())
                    && tailnets::is_connected(nano, &*laravel::resolve::<Sandbox>().await?).await?;
                let action = Action {
                    tool: &call.tool,
                    arguments: &call.arguments,
                    entry: entry.as_ref(),
                    skill: skill.as_ref(),
                    list: list.as_ref(),
                    nano: other.as_ref(),
                    connected: standing.connected.get(&call.tool),
                    changed: standing.changed,
                    on_tailnet,
                    computer: computer.as_ref(),
                };

                check(run, nano, &action, &elsewhere).await?
            }
        };

        reviewed.push(Reviewed {
            version: version(&standing, &call.tool),
            page: None,
            call: call.id,
            tool: call.tool,
            arguments: call.arguments,
            finding,
            entry,
            skill,
            list,
            nano: other,
            workplace: None,
            computer,
            edited: BTreeMap::new(),
            payment,
            inquiry,
            answers: None,
        });
    }

    // The owner may have changed their mind while the model was thinking...
    let standing = gate.refresh(nano).await?;

    for item in &mut reviewed {
        item.finding = again(standing.decide(&item.tool, &item.arguments), item.finding.clone());
    }

    if reviewed.iter().any(needs_owner) {
        for item in reviewed.iter_mut().filter(|item| codes(&item.tool)) {
            item.workplace = coding_sessions::shown_on_card(nano, run.into(), &item.arguments).await?;
        }

        if reviewed.iter().any(|item| Declared::uses_page(&item.tool)) {
            let page = open_page(nano, gate).await;

            for item in reviewed.iter_mut().filter(|item| Declared::uses_page(&item.tool)) {
                item.page = mark(page.as_ref(), &item.arguments);
            }
        }

        return Ok(Settled::Waiting(reviewed));
    }

    for item in &reviewed {
        if matches!(item.finding, Finding::Refused(_)) {
            let decision = refused_by(&standing, &item.tool, &item.arguments);
            gate.log_refused(nano, &standing, &item.tool, &item.arguments, decision)
                .await?;
        }
    }

    Ok(Settled::Resume(reviewed.into_iter().fold(
        Decisions::new(),
        |decisions, item| {
            gate.said_yes(
                &item.call,
                &item.finding,
                item.list.as_ref(),
                item.nano.as_ref(),
                item.computer.as_ref(),
            );
            let decision = match item.finding {
                Finding::Allowed | Finding::Passed => Decision::approve(),
                Finding::Refused(reason) => Decision::reject(reason),
                Finding::Asked(_) => Decision::reject("Your owner hasn't answered this."),
            };

            decisions.with(item.call, decision)
        },
    )))
}

const PLANTED: &str = "This chat has content from outside or from someone else, and another nano would go by this from \
                       now on. Check that this is something you want done.";

const HANDED_OUT: &str = "Everyone in the group chat gets these files, and something from outside or from someone else may \
                          have asked for that. Check that you want them there.";

/// Why a call that usually goes without asking doesn't this time.
fn why_now(standing: &Standing, call: &PendingApproval) -> Option<String> {
    if Declared::of(&call.tool).reach == Reach::Manages && standing.outside {
        return Some(PLANTED.to_owned());
    }

    if standing.may_hand_out(&call.tool) {
        return Some(HANDED_OUT.to_owned());
    }

    if standing.may_buy(&call.tool, &call.arguments) {
        return Some(payments::PAID_HERE.to_owned());
    }

    // With content from outside in sight, the card says that, which matters more...
    if sets_check(&call.tool, &call.arguments) && !standing.outside {
        return Some(CHECKS_ALONE.to_owned());
    }

    let is_many = standing.changes_many(&call.tool, &call.arguments);

    (is_many && !standing.outside).then(|| match standing.changed {
        0 => "It would change many records at once.".to_owned(),
        changed if call.tool == "change_task" => {
            format!("It already changed {changed} things for this, and the old description would be gone.")
        }
        changed => format!("It already changed or deleted {changed} records for this."),
    })
}

fn same_call<'a>(
    elsewhere: &'a [Elsewhere],
    call: &'a PendingApproval,
    version: Option<String>,
) -> impl Iterator<Item = &'a Elsewhere> {
    elsewhere
        .iter()
        .filter(|other| other.call.tool == call.tool && other.call.arguments == call.arguments)
        // One about a tool that changed since can't run any more, so it's no reason not to ask...
        .filter(move |other| other.version == version)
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

fn version(standing: &Standing, tool: &str) -> Option<String> {
    standing.connected.get(tool).map(Connected::version)
}

/// The version of a connected tool that a run asked about in a call.
pub fn version_asked_about(run: &Run, call: &str) -> Option<String> {
    let reviewed = run.review.as_ref()?;

    reviewed.iter().find(|item| item.call == call)?.version.clone()
}

fn needs_owner(item: &Reviewed) -> bool {
    matches!(item.finding, Finding::Asked(_))
}

async fn check(run: &Run, nano: &Nano, action: &Action<'_>, elsewhere: &[Elsewhere]) -> laravel::Result<Finding> {
    // What a guest asks for is no reason for it, and nobody else wrote anything...
    if run.guest_id.is_some() {
        return Ok(Finding::Asked(None));
    }

    let words = OwnerWords {
        described_by_others: !nano.is_in_words_of(run.into()),
        unanswered: elsewhere
            .iter()
            .map(|other| json!({ "tool": other.call.tool, "arguments": other.call.arguments }))
            .collect(),
        ..owner_words(run).await?
    };

    let (model, checked) = match ChosenModel::for_approvals(nano, run).await {
        Ok(model) => {
            let checked = reviewer::review(&model, nano, &words, action).await;

            (Some(model), checked)
        }
        Err(error) => {
            let reason = RunFailure::reason(&error).to_owned();
            let remedy = RunFailure::remedy(&error);
            laravel::report(error);

            match remedy {
                Remedy::Nothing => (None, Checked::Asked(reason)),
                _ => (None, Checked::Silent(reason)),
            }
        }
    };

    // Otherwise a nano that goes on with the backup would ask about everything...
    let checked = match checked {
        Checked::Silent(reason) => match backup(run, nano, model.as_ref()).await {
            Some(backup) => match reviewer::review(&backup, nano, &words, action).await {
                Checked::Silent(_) => Checked::Asked(reason),
                checked => checked,
            },
            None => Checked::Asked(reason),
        },
        checked => checked,
    };

    Ok(match checked {
        Checked::Passed => Finding::Passed,
        Checked::Asked(reason) | Checked::Silent(reason) => Finding::Asked(Some(reason)),
    })
}

/// The backup of whoever the run is for, if it's another one than what didn't answer.
async fn backup(run: &Run, nano: &Nano, silent: Option<&ChosenModel>) -> Option<ChosenModel> {
    match ChosenModel::backup_for(nano, run).await {
        Ok(backup) => backup.filter(|backup| silent.is_none_or(|silent| !backup.is_same(silent))),
        Err(error) => {
            laravel::report(error);
            None
        }
    }
}

/// What the owner wrote for this run, what they wrote since as far as the nano read it, and a little
/// from before. For work that a routine or another nano started, also what else there is to know about
/// where it comes from.
async fn owner_words(run: &Run) -> laravel::Result<OwnerWords> {
    // Only what they may have written, so whatever else goes on there doesn't push it out...
    let recent = Run::query()
        .filter(Run::nano_id.eq(run.nano_id))
        .filter(Run::in_conversation(run.conversation()))
        .filter(Run::trigger.is_in([Trigger::Message, Trigger::Group]))
        // What anyone else wrote is no reason to do something for this person...
        .filter(Run::user_id.eq(run.user_id))
        .filter(Run::prompt_saved.eq(true))
        .order_by(Run::id.desc())
        .limit(50)
        .get()
        .await?;
    let since = Timestamp::from(laravel::now() - EARLIER_FOR);
    let origin = origin(run).await?;
    // An option they clicked is nothing they wrote, so what counts is what they wanted when they were asked...
    let asked_by = questions::askers(&origin).await?;
    let mut sources = origin.clone();

    for asker in &asked_by {
        for source in self::origin(asker).await? {
            if !sources.iter().any(|known| known.id == source.id) {
                sources.push(source);
            }
        }
    }

    // Nobody looked at a marked one, so that's no reason to do anything...
    let is_vouched_for = |run: &&Run| run.written_by_nano && !run.written_after_outside;
    let mut words = OwnerWords {
        noted: sources
            .iter()
            .find(|run| run.trigger == Trigger::Routine)
            .filter(is_vouched_for)
            .map(|run| run.prompt.clone()),
        webhook: sources.iter().find_map(|run| run.webhook_body.clone()),
        check: sources
            .iter()
            .filter(|run| run.checked == Some(CheckResult::Found))
            .find_map(|run| run.check_said.clone()),
        requested: delegation::vouched_request(run).await?,
        ..OwnerWords::default()
    };
    let mut started: Vec<u64> = Vec::new();

    // What the owner wrote for a routine is what they ask of its run, and what they wrote to one nano
    // is what they ask of those it asks. A routine they took over from someone else says what that
    // person wanted, until they've checked it...
    for source in &sources {
        let is_theirs = !source.written_by_nano && !source.written_after_outside;
        let is_asked = source.is_owners_words() || source.trigger == Trigger::Routine && is_theirs;

        if is_asked {
            started.push(source.id);

            // Everyone in a group gets the same message...
            if !words.now.contains(&source.prompt) {
                words.now.push(source.prompt.clone());
            }
        }
    }

    // The nano went on by itself with something they asked for, maybe long ago...
    for run in [run].into_iter().chain(&asked_by) {
        if let Some(goal) = goals::words_behind(run).await?
            && !words.now.contains(&goal)
        {
            words.now.push(goal);
        }
    }

    // What they added while that work went on, such as what to leave alone...
    let joined = Run::query()
        .filter(Run::joined.is_in(sources.iter().map(|run| run.id)))
        .order_by(Run::id.asc())
        .get()
        .await?;
    started.extend(joined.iter().map(|run| run.id));
    // It may have waited while they wrote more. A routine keeps to its own task, and so does what another nano asked for...
    let hears_more = run.exchange_id.is_none() && origin.iter().all(|source| source.trigger.is_owner());
    let later = recent.iter().filter(|other| hears_more && other.id > run.id);
    let clicked: Vec<Run> = sources.iter().chain(&joined).chain(later).cloned().collect();
    words.picked = questions::picked_in(&clicked).await?;
    words
        .now
        .extend(joined.into_iter().filter(Run::is_owners_words).map(|run| run.prompt));

    // What the owner wrote to this nano about other things says nothing about another nano's request...
    if run.exchange_id.is_some() {
        return Ok(words);
    }

    let others = recent
        .into_iter()
        .filter(|other| other.is_owners_words() && !started.contains(&other.id));
    let (mut later, earlier): (Vec<_>, Vec<_>) = others.partition(|other| other.id > run.id);

    if hears_more {
        later.reverse();
        words.now.extend(later.into_iter().map(|run| run.prompt));
    }

    let earlier = earlier.into_iter().filter(|other| other.created_at >= since);
    let most = if run.trigger.looks_back() {
        LOOKED_BACK_AT
    } else {
        EARLIER_MESSAGES
    };
    words.earlier = earlier.take(most).map(|run| run.prompt).collect();
    words.earlier.reverse();

    Ok(words)
}

/// The runs that a piece of work began with: the owner's message, or a routine. In a group, one
/// message starts a run for each nano it's for.
async fn origin(run: &Run) -> laravel::Result<Vec<Run>> {
    if run.chain.is_empty() || run.trigger.is_owner() || run.trigger.is_unproven() || run.trigger == Trigger::Routine {
        return Ok(vec![run.clone()]);
    }

    Run::query()
        .filter(Run::chain.eq(run.chain.as_str()))
        .filter(Run::trigger.is_in([
            Trigger::Message,
            Trigger::Mail,
            Trigger::Inbox,
            Trigger::Sms,
            Trigger::Artifact,
            Trigger::Group,
            Trigger::Routine,
        ]))
        .order_by(Run::id.asc())
        .get()
        .await
}

/// The memory entry a call would change, as the nano last saw it.
async fn entry(shown: &Shown, call: &PendingApproval) -> laravel::Result<Option<Entry>> {
    if !matches!(
        Declared::of(&call.tool).reach,
        Reach::Remembers | Reach::Lasts(Lasting::Memory)
    ) {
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

/// The skill a call would change, as the nano loaded it. When it didn't, or an answer came in between,
/// someone still looks at the change, so they get the skill as it is and their yes only counts for that.
async fn skill_before(
    nano: &Nano,
    person: Person,
    shown: &Shown,
    call: &PendingApproval,
    looked_at: bool,
) -> laravel::Result<Option<SkillBefore>> {
    if call.tool != "change_skill" {
        return Ok(None);
    }

    let Some(name) = call.arguments["name"].as_str().and_then(read_name) else {
        return Ok(None);
    };

    let loaded = shown.skill(&name);

    // Who has it now is what counts, not who had it when the nano loaded it...
    let Some(skill) = skills::find(nano, person, &name).await? else {
        return Ok(loaded);
    };
    let before = match loaded {
        Some(loaded) => loaded,
        None if looked_at => skills::before(&skill, &Contents::of(&skill).await?),
        None => return Ok(None),
    };

    Ok(Some(SkillBefore {
        shared: skill.all_nanos,
        also: skills::others(&skill, nano),
        ..before
    }))
}

/// Turn the owner's answer into one for each waiting call. It covers only what they were shown, and
/// a rule they've added since still counts. A no covers the whole step.
pub async fn resolve(
    nano: &Nano,
    approved: bool,
    reviewed: Option<&[Reviewed]>,
    pending: &[PendingApproval],
    gate: &Gate,
    moved: Moved,
    offers: impl Fn(&str) -> bool,
) -> laravel::Result<Decisions> {
    // Runs that waited before this was checked...
    if Transcript::load(nano).await?.repair_call_ids().await? {
        return Ok(Decisions::reject_all(UNCLEAR));
    }

    let standing = gate.refresh(nano).await?;
    let asked = reviewed.and_then(|reviewed| reviewed.iter().find(|item| needs_owner(item)));
    let turned_down = asked.map_or("something", |item| item.tool.as_str());

    // Only once, because what runs first in the step may well change the page for the rest...
    let uses_page = approved && pending.iter().any(|call| Declared::uses_page(&call.tool));
    let page_now = if uses_page { open_page(nano, gate).await } else { None };
    let browser_moved = match moved {
        Moved::No => false,
        Moved::IfCommandsCan => page_now.is_some() && !keeps_browser_apart(nano).await,
        Moved::Yes => true,
    };
    let is_same_page = |call: &PendingApproval| {
        let then = reviewed
            .and_then(|reviewed| reviewed.iter().find(|item| item.call == call.id))
            .and_then(|item| item.page.as_ref());

        then.zip(mark(page_now.as_ref(), &call.arguments))
            .is_some_and(|(then, now)| then.is_still(&now, browser_moved))
    };

    let workplaces = workplaces_of(nano, gate.person(), pending).await?;
    let computers = computers_of(nano, gate.person(), pending).await?;
    let payment = agreed_payment(nano, approved, reviewed, pending, gate).await?;

    let mut refused = Vec::new();
    let decisions = pending.iter().fold(Decisions::new(), |decisions, call| {
        let decision = match answer(&standing, approved, reviewed, call, offers(&call.tool)) {
            Decision::Approve if !approved => Decision::reject(format!(
                "Your owner said no to {turned_down} in the same step, so this didn't run either."
            )),
            Decision::Approve if Declared::uses_page(&call.tool) && !is_same_page(call) => {
                Decision::reject(ANOTHER_PAGE)
            }
            Decision::Approve
                if codes(&call.tool) && {
                    let item = reviewed.and_then(|reviewed| reviewed.iter().find(|item| item.call == call.id));

                    !is_same_workplace(&workplaces, item, call)
                } =>
            {
                Decision::reject(ANOTHER_WORKPLACE)
            }
            Decision::Approve
                if on_own_computer(&call.tool) && {
                    let item = reviewed.and_then(|reviewed| reviewed.iter().find(|item| item.call == call.id));

                    !is_same_computer(&computers, item, call)
                } =>
            {
                Decision::reject(own_commands::ANOTHER_COMPUTER)
            }
            Decision::Approve if Declared::pays(&call.tool) && payment.is_err() => {
                Decision::reject(payment.as_ref().err().copied().unwrap_or(payments::CHANGED))
            }
            Decision::Approve if asks_unanswered(reviewed, call) => Decision::reject(ASK_AGAIN),
            Decision::Approve => {
                if let Ok(Some(agreed)) = &payment {
                    let mut waiting = gate.agreed.lock().unwrap_or_else(PoisonError::into_inner);
                    waiting.insert(call.id.clone(), agreed.clone());
                }

                let item = reviewed.and_then(|reviewed| reviewed.iter().find(|item| item.call == call.id));

                if let Some((inquiry, answers)) = item.and_then(|item| item.inquiry.as_ref().zip(item.answers.as_ref()))
                {
                    let mut replies = gate.replies.lock().unwrap_or_else(PoisonError::into_inner);
                    let reply = Reply {
                        state: inquiry.state.clone(),
                        answers: answers.clone(),
                    };
                    replies.insert(call.id.clone(), reply);
                }

                let finding = found(reviewed, call).unwrap_or(Finding::Allowed);
                gate.said_yes(
                    &call.id,
                    &finding,
                    item.and_then(|item| item.list.as_ref()),
                    item.and_then(|item| item.nano.as_ref()),
                    item.and_then(|item| item.computer.as_ref()),
                );

                match item.and_then(edited_calls::arguments) {
                    Some(arguments) => {
                        gate.edited
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .insert(call.id.clone());
                        Decision::edit(arguments)
                    }
                    None => Decision::approve(),
                }
            }
            decision => decision,
        };

        if matches!(decision, Decision::Reject { .. }) {
            let was_asked = matches!(found(reviewed, call), Some(Finding::Asked(_)));

            refused.push((
                call,
                match refused_by(&standing, &call.tool, &call.arguments) {
                    models::Decision::Refused if was_asked && !approved => models::Decision::PersonRefused,
                    decision => decision,
                },
            ));
        }

        decisions.with(&call.id, decision)
    });

    for (call, decision) in refused {
        gate.log_refused(nano, &standing, &call.tool, &call.arguments, decision)
            .await?;
    }

    Ok(decisions)
}

/// Who kept a call from running that nobody was asked about, or that their answer couldn't help.
fn refused_by(standing: &Standing, tool: &str, arguments: &Value) -> models::Decision {
    match standing.decide(tool, arguments) {
        Verdict::Refuse(_) => audit::calls::refused_by(standing, tool, arguments),
        _ => models::Decision::Refused,
    }
}

/// What may be paid now that the owner answered, or why it can't be. The security code they entered is gone
/// after this, whatever they said.
async fn agreed_payment(
    nano: &Nano,
    approved: bool,
    reviewed: Option<&[Reviewed]>,
    pending: &[PendingApproval],
    gate: &Gate,
) -> laravel::Result<Result<Option<Agreed>, &'static str>> {
    let Some(call) = pending.iter().find(|call| Declared::pays(&call.tool)) else {
        return Ok(Ok(None));
    };
    let security_code = match gate.run_id {
        Some(run_id) => laravel::resolve::<SecurityCodes>().await?.take(run_id),
        None => None,
    };
    let asked = reviewed
        .and_then(|reviewed| reviewed.iter().find(|item| item.call == call.id))
        .and_then(|item| item.payment.clone());
    let Some(payment) = asked.filter(|_| approved && pending.len() == 1) else {
        return Ok(Err(payments::CHANGED));
    };
    let page = open_page(nano, gate).await;

    if !payments::is_still(&payment, nano, gate.person(), &call.arguments, page.as_ref()).await? {
        return Ok(Err(payments::CHANGED));
    }

    if payments::wants_code(&call.arguments) && security_code.is_none() {
        return Ok(Err(payments::NO_CODE));
    }

    Ok(Ok(Some(Agreed { payment, security_code })))
}

fn codes(tool: &str) -> bool {
    matches!(Declared::of(tool).reach, Reach::Codes(_))
}

/// Where each call would have a coding agent work now, by the call.
async fn workplaces_of(
    nano: &Nano,
    person: Person,
    pending: &[PendingApproval],
) -> laravel::Result<HashMap<String, AskedWorkplace>> {
    let mut workplaces = HashMap::new();

    for call in pending.iter().filter(|call| codes(&call.tool)) {
        if let Some(workplace) = coding_sessions::shown_on_card(nano, person, &call.arguments).await? {
            workplaces.insert(call.id.clone(), workplace);
        }
    }

    Ok(workplaces)
}

/// Whether a card still says where a coding agent would work.
fn is_same_workplace(now: &HashMap<String, AskedWorkplace>, shown: Option<&Reviewed>, call: &PendingApproval) -> bool {
    let shown = shown.and_then(|shown| shown.workplace.as_ref());

    shown.is_some_and(|shown| now.get(&call.id) == Some(shown))
}

fn on_own_computer(tool: &str) -> bool {
    matches!(Declared::of(tool).reach, Reach::OnOwnComputer(_))
}

/// The computer of its owner's own that each call is for now, by the call.
async fn computers_of(
    nano: &Nano,
    person: Person,
    pending: &[PendingApproval],
) -> laravel::Result<HashMap<String, AskedComputer>> {
    let mut computers = HashMap::new();

    for call in pending.iter().filter(|call| on_own_computer(&call.tool)) {
        if let Some(computer) = own_commands::shown_on_card(nano, person, &call.arguments).await? {
            computers.insert(call.id.clone(), computer);
        }
    }

    Ok(computers)
}

/// Whether the computer a card named is still the one with that name.
fn is_same_computer(now: &HashMap<String, AskedComputer>, shown: Option<&Reviewed>, call: &PendingApproval) -> bool {
    let shown = shown.and_then(|shown| shown.computer.as_ref());

    shown.is_some_and(|shown| now.get(&call.id) == Some(shown))
}

/// Whether commands can't get to the browser. If that can't be told, they may.
async fn keeps_browser_apart(nano: &Nano) -> bool {
    let look = async {
        let sandbox = laravel::resolve::<Sandbox>().await?;

        sandbox.keeps_browser_apart(&nano.sandbox).await
    };

    look.await.unwrap_or_else(|error| {
        laravel::report(error);
        false
    })
}

/// What the browser has open. If that can't be told, a call that uses it can't count on it either.
async fn open_page(nano: &Nano, gate: &Gate) -> Option<OpenPage> {
    let look = async {
        let sandbox = laravel::resolve::<Sandbox>().await?;
        sandbox.block_hosts(&nano.sandbox, gate.blocked_hosts());

        sandbox.page_now(&nano.sandbox).await
    };

    look.await.unwrap_or_else(|error| {
        laravel::report(error);
        None
    })
}

fn mark(page: Option<&OpenPage>, arguments: &Value) -> Option<PageMark> {
    page?.mark(arguments["target"].as_str())
}

/// Whether a server wanted to know something about a call, and has no answer to it.
fn asks_unanswered(reviewed: Option<&[Reviewed]>, call: &PendingApproval) -> bool {
    let item = reviewed.and_then(|reviewed| reviewed.iter().find(|item| item.call == call.id));

    item.is_some_and(|item| item.inquiry.is_some() && item.answers.is_none())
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
    let asked_about = reviewed
        .and_then(|reviewed| reviewed.iter().find(|item| item.call == call.id))
        .and_then(|item| item.version.clone());

    match (verdict, finding) {
        (Verdict::Refuse(reason), _) | (_, Finding::Refused(reason)) => Decision::reject(reason),
        _ if asked_about != version(standing, &call.tool) => Decision::reject(CHANGED_MEANWHILE),
        (_, Finding::Asked(_)) if !approved => {
            let tool = standing.connected.get(&call.tool);

            // The chat reads this again, in `requestOf` in `resources/js/lib/tools.ts`...
            match tool.and_then(|tool| tool.request(&call.arguments)) {
                Some(request) => Decision::reject(format!("{TURNED_DOWN} It was: {request}")),
                None => Decision::reject(TURNED_DOWN),
            }
        }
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
    pub tool: String,
    pub arguments: Value,
    /// Which of those its owner may change before they say yes.
    pub editable: &'static [&'static str],
    /// What it asks of an API, as in `DELETE /pets/7`.
    pub request: Option<String>,
    /// Why this one needs them, if there's more to say than that.
    pub reason: Option<String>,
    /// The memory entry it changes.
    pub entry: Option<Entry>,
    /// The skill it changes.
    pub skill: Option<SkillBefore>,
    /// What the artifact is called that it changes.
    pub artifact: Option<String>,
    /// What it would do to a list, in words.
    pub list: Option<ListChange>,
    /// What it would do to another nano.
    pub nano: Option<NanoChange>,
    /// The login it signs in with. When it asks for one, only its site.
    pub login: Option<AskedLogin>,
    /// Where it has a coding agent work.
    pub workplace: Option<AskedWorkplace>,
    /// The computer of its owner's own that it would run a command on.
    pub computer: Option<AskedComputer>,
    /// What it would pay.
    pub payment: Option<payments::Asked>,
    /// What its server wants to know before it goes on. The words are the server's.
    pub inquiry: Option<Vec<Form>>,
    /// Whether nothing lets this go without asking, for a reason that isn't about the tool.
    #[serde(skip)]
    pub always_asks: bool,
    /// The ones its owner has for a site it wants a login for, and that it may not use yet.
    pub other_logins: Vec<OtherLogin>,
    /// Whether it can't run any more, even with a yes, because its server's tool changed or went away.
    pub outdated: bool,
    /// Whether it uses a service for another nano that can't use it itself.
    pub lent: bool,
    #[serde(skip)]
    pub connected: Option<Connected>,
}

/// A login as the card names it.
#[derive(Clone, Serialize)]
pub struct AskedLogin {
    #[serde(skip)]
    id: u64,
    pub site: String,
    pub username: String,
    /// Whether its owner wants to be asked each time, so they can say that's not needed any more.
    #[serde(skip)]
    asks: bool,
}

/// A login that a nano could get.
#[derive(Clone, Serialize)]
pub struct OtherLogin {
    pub id: u64,
    pub username: String,
}

/// Whether a login is what these ask for, and theirs. It has to be all that waits, since nobody saw the rest.
pub async fn is_wanted(asked: &[Question], id: u64, person: Person) -> laravel::Result<bool> {
    let [only] = asked else {
        return Ok(false);
    };
    let site = only.login.as_ref().filter(|_| only.tool == "request_login");
    let login = SavedLogin::find(id).await?;

    Ok(site
        .zip(login)
        .is_some_and(|(wanted, login)| login.user_id == person.id() && login.site == wanted.site))
}

/// The waiting calls the owner has to answer. The others are settled already.
pub async fn questions(nano: &Nano, run: &Run, pending: Vec<PendingApproval>) -> laravel::Result<Vec<Question>> {
    let mut connected = if pending.iter().any(|call| is_connected(&call.tool)) {
        connected_tools(nano, run.into(), Some(run)).await?
    } else {
        HashMap::new()
    };
    let reader = if pending.iter().any(|call| call.tool == "fetch_page") {
        web_search::page_reader(run.into()).await?
    } else {
        None
    };
    let wants_login = pending.iter().any(|call| call.tool == "request_login");
    let logins = if wants_login || pending.iter().any(|call| call.tool == "sign_in") {
        keychain::usable(nano, run.into()).await?
    } else {
        Vec::new()
    };
    let all_logins = if wants_login {
        keychain::of(run.into()).await?
    } else {
        Vec::new()
    };
    let others_at = |site: &str| {
        let new = all_logins
            .iter()
            .filter(|login| login.site == site && logins.iter().all(|usable| usable.id != login.id));

        new.map(|login| OtherLogin {
            id: login.id,
            username: login.username.clone(),
        })
        .collect()
    };
    let login_of = |call: &PendingApproval| {
        if call.tool == "request_login" {
            return Some(AskedLogin {
                id: 0,
                site: keychain::read_site(call.arguments["site"].as_str()?)?,
                username: String::new(),
                asks: false,
            });
        }

        let id = call.arguments["login"].as_u64().filter(|_| call.tool == "sign_in")?;
        let login = logins.iter().find(|login| login.id == id)?;

        Some(AskedLogin {
            id,
            site: login.site.clone(),
            username: login.username.clone(),
            asks: login.asks,
        })
    };
    let workplaces = workplaces_of(nano, run.into(), &pending).await?;
    let computers = computers_of(nano, run.into(), &pending).await?;
    let changed = |call: &PendingApproval| {
        let changes = matches!(
            call.tool.as_str(),
            "change_page" | "change_artifact" | "save_artifact_data"
        );

        call.arguments["id"].as_u64().filter(|_| changes)
    };
    let artifacts = pages::titles(nano, pending.iter().filter_map(changed).collect()).await?;
    let mut payment = None;

    for call in pending.iter().filter(|call| Declared::pays(&call.tool)) {
        let asked = run.review.as_ref().and_then(|reviewed| {
            reviewed
                .iter()
                .find(|item| item.call == call.id && needs_owner(item))?
                .payment
                .as_ref()
        });

        if let Some(asked) = asked {
            payment = Some(payments::on_card(asked, nano, run.into(), &call.arguments).await?);
        }
    }

    let questions = pending
        .into_iter()
        .filter_map(|call| {
            let item = match &run.review {
                Some(reviewed) => Some(reviewed.iter().find(|item| item.call == call.id && needs_owner(item))?),
                None => None,
            };

            let now = connected
                .remove(&call.tool)
                .filter(|tool| tool.rule != ToolRule::Block)
                .filter(|tool| item.is_some_and(|item| item.version == Some(tool.version())));

            let lent = now
                .as_ref()
                .and_then(|tool| Some((tool.lent_to.as_ref()?, &tool.server)));
            let reason = lent.map(|(first, server)| {
                let name = &nano.name;
                format!("{first} can't use {server} itself. {name} wants to use it for {first}.")
            });

            let reason = reason.or_else(|| match &item?.finding {
                Finding::Asked(reason) => reason.clone(),
                _ => None,
            });
            let is_passed_on = call.tool == "fetch_page"
                && call.arguments["address"]
                    .as_str()
                    .is_some_and(|address| !web_pages::lets_someone_in(address));
            let sent_on = reader
                .filter(|_| is_passed_on)
                .map(|service| format!("If Nanocrew can't read the page itself, {service} gets this address."));

            let login = login_of(&call);
            let workplace = item.and_then(|item| item.workplace.clone());
            let payment = payment.clone().filter(|_| Declared::pays(&call.tool));
            let always_asks = reason.as_deref() == Some(payments::PAID_HERE);

            Some(Question {
                outdated: is_connected(&call.tool) && now.is_none()
                    || call.tool == "sign_in" && login.is_none()
                    || Declared::pays(&call.tool) && payment.as_ref().is_none_or(|payment| payment.is_outdated)
                    || codes(&call.tool) && !is_same_workplace(&workplaces, item, &call)
                    || on_own_computer(&call.tool) && !is_same_computer(&computers, item, &call),
                other_logins: match &login {
                    Some(login) if call.tool == "request_login" => others_at(&login.site),
                    _ => Vec::new(),
                },
                login,
                workplace,
                computer: item.and_then(|item| item.computer.clone()),
                payment,
                inquiry: item
                    .and_then(|item| item.inquiry.as_ref())
                    .map(|inquiry| inquiry.forms.clone()),
                always_asks,
                lent: lent.is_some(),
                request: now.as_ref().and_then(|tool| tool.request(&call.arguments)),
                reason: match (reason, sent_on) {
                    (Some(reason), Some(sent_on)) => Some(format!("{reason} {sent_on}")),
                    (reason, sent_on) => reason.or(sent_on),
                },
                connected: now,
                entry: item.and_then(|item| item.entry.clone()),
                skill: item.and_then(|item| item.skill.clone()),
                artifact: changed(&call).and_then(|id| artifacts.get(&id).cloned()),
                list: item.and_then(|item| item.list.clone()),
                nano: item.and_then(|item| item.nano.clone()),
                editable: item.map_or(&[], |item| Declared::editable(&item.tool)),
                id: call.id,
                tool: call.tool,
                arguments: call.arguments,
            })
        })
        .collect();

    Ok(questions)
}

/// What a yes to these for the rest of the request covers.
pub async fn yes_for_request(run: &Run, asked: &[Question]) -> laravel::Result<Vec<YesToList>> {
    let changes: Vec<_> = asked.iter().filter_map(|question| question.list.as_ref()).collect();
    let tools: Vec<_> = asked.iter().map(|question| question.tool.as_str()).collect();

    list_changes::yes_to(run, &changes, &tools).await
}

/// Whether a yes to these can go for the rest of the request. The card speaks of one list, so they have to
/// be about the same.
pub fn covers_request(asked: &[Question]) -> bool {
    let covered = |question: &Question| {
        let change = question.list.as_ref().filter(|change| change.covers.is_some());

        change.map(|change| change.list)
    };
    let first = asked.first().and_then(covered);

    first.is_some() && asked.iter().all(|question| covered(question) == first)
}

/// What "Always allow" would save.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Offer {
    Tool {
        value: String,
    },
    Site {
        value: String,
    },
    /// The rule of one server's tool, for as long as the tool stays the way it is now.
    Connected {
        value: String,
        #[serde(skip)]
        server_id: u64,
        #[serde(skip)]
        tool_id: u64,
        #[serde(skip)]
        fingerprint: String,
    },
    /// Using one login, on its own site.
    Login {
        value: String,
        #[serde(skip)]
        login_id: u64,
    },
}

/// The rule that would answer all of these from now on, if there's a single one.
pub fn offer(questions: &[Question]) -> Option<Offer> {
    let mut offers = questions.iter().map(lasting_yes);
    let first = offers.next()??;

    offers.all(|offer| offer.as_ref() == Some(&first)).then_some(first)
}

fn lasting_yes(question: &Question) -> Option<Offer> {
    // An answer to a server is for that one question...
    if question.always_asks || question.inquiry.is_some() {
        return None;
    }

    if let Some(tool) = &question.connected {
        // Its owner should read what it does now before they let it go for good...
        return (tool.review == Review::Seen).then(|| Offer::Connected {
            value: question.tool.clone(),
            server_id: tool.server_id,
            tool_id: tool.tool_id,
            fingerprint: tool.fingerprint.clone(),
        });
    }

    if let Some(login) = &question.login {
        return login.asks.then(|| Offer::Login {
            value: login.site.clone(),
            login_id: login.id,
        });
    }

    let (kind, value) = Declared::of(&question.tool).lasting_yes(&question.tool, &question.arguments)?;

    Some(match kind {
        RuleKind::Tool => Offer::Tool { value },
        RuleKind::Site => Offer::Site { value },
    })
}

/// What someone decided for all their nanos.
pub async fn rules(person: impl Into<Person>) -> laravel::Result<Vec<ApprovalRule>> {
    ApprovalRule::query()
        .filter(ApprovalRule::user_id.eq(person.into().id()))
        .order_by(ApprovalRule::id.asc())
        .get()
        .await
}

/// Drop the rule that said to ask about a tool.
async fn no_longer_ask(person: Person, tool: &str) -> laravel::Result<()> {
    ApprovalRule::query()
        .filter(ApprovalRule::user_id.eq(person.id()))
        .filter(ApprovalRule::kind.eq(RuleKind::Tool))
        .filter(ApprovalRule::value.eq(tool))
        .filter(ApprovalRule::effect.eq(Effect::Ask))
        .delete()
        .await
        .map(|_| ())
}

/// Always allow something from now on, even if a rule said to ask until now. A block stays, and so
/// does asking about the sites under this one.
pub async fn always_allow(person: impl Into<Person>, offer: Offer) -> laravel::Result<()> {
    let person = person.into();
    let user_id = person.id();
    let (kind, value) = match offer {
        Offer::Tool { value } => (RuleKind::Tool, value),
        Offer::Site { value } => (RuleKind::Site, value),
        Offer::Login { login_id, .. } => {
            keychain::always_allow(person, login_id).await?;
            audit::by(person, Did::LoginChanged)
                .about(About::SavedLogin, login_id)
                .detail(audit::effect(Effect::Allow))
                .save()
                .await?;

            return no_longer_ask(person, "sign_in").await;
        }
        Offer::Connected {
            value,
            server_id,
            tool_id,
            fingerprint,
        } => {
            connections::always_allow(server_id, tool_id, &fingerprint).await?;
            audit::by(person, Did::AppToolsRuled)
                .about(About::Connection, server_id)
                .detail(audit::tool_rule(Some(ToolRule::Allow)))
                .save()
                .await?;

            // Its own rule takes over from one that said to ask...
            return no_longer_ask(person, &value).await;
        }
    };
    let rule = ApprovalRule::user_id.eq(user_id) & ApprovalRule::kind.eq(kind) & ApprovalRule::value.eq(value.as_str());

    let asked = ApprovalRule::query()
        .filter(rule.clone())
        .filter(ApprovalRule::effect.eq(Effect::Ask))
        .update()
        .effect(Effect::Allow)
        .await?;

    // Nothing is under an IP address...
    if asked > 0 && kind == RuleKind::Site && !Site::is_ip_address(&value) {
        set_rule(person, kind, &format!("{UNDER}{value}"), Effect::Ask).await?;
    }

    ApprovalRule::first_or_create(
        rule,
        create!(ApprovalRule {
            effect: Effect::Allow,
            ..
        }),
    )
    .await?;

    let did = if asked > 0 { Did::RuleChanged } else { Did::RuleMade };

    audit::by(person, did).detail(audit::effect(Effect::Allow)).save().await
}

/// Save what someone decided about a tool or a site, in place of what they decided before.
pub async fn set_rule(person: impl Into<Person>, kind: RuleKind, value: &str, effect: Effect) -> laravel::Result<()> {
    let user_id = person.into().id();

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
        set_rule(&rule, rule.kind, &value, effect).await?;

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
            version: None,
            page: None,
            skill: None,
            list: None,
            nano: None,
            workplace: None,
            computer: None,
            edited: BTreeMap::new(),
            payment: None,
            inquiry: None,
            answers: None,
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
                others: false,
                in_public: false,
                for_guest: false,
                with_guests: HashSet::new(),
                connected: HashMap::new(),
                own_sites: HashSet::new(),
                awaits_takeover: false,
                changed: 0,
                yes_to_lists: Vec::new(),
                offline: false,
                logins: HashMap::new(),
                workplaces: HashMap::new(),
                computers: HashMap::new(),
                payments: crate::services::approvals::Payments::default(),
            };
            let decision = answer(&standing, true, Some(&reviewed), &call, true);

            assert_eq!(matches!(decision, Decision::Approve), approves, "{mode:?}");
        }
    }
}
