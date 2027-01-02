//! What a nano works with in one run: its computer, who it can ask, and what its person set up for it.
//!
//! All of it is looked up once, when the run begins, so nothing changes under a nano that's in the middle of
//! something. Only the model can, when it doesn't answer (`actions::tries`).

use std::sync::Arc;

use laravel::ai::{Agent, ForUser, PendingPrompt};

use crate::actions::approvals::Gate;
use crate::actions::guest_chats::{self, Visitor};
use crate::actions::mail::{others, writing};
use crate::actions::nanos::PARTICIPANT;
use crate::actions::runs::on_heap;
use crate::actions::steering::{self, Steering};
use crate::actions::transcripts::Transcript;
use crate::actions::tries::With;
use crate::actions::{
    call_settings, coding_sessions, computers, heard, history, keychain, making_pictures, meeting_settings,
    own_computers, payment_cards, people, routine_runs, spaces, subagents, tailnets, web_search, work_history,
};
use crate::ai::memory::Shown;
use crate::ai::repeats::Repeats;
use crate::ai::summary::Summarizer;
use crate::ai::thinking::Thinking;
use crate::ai::{Abilities, Connections, NanoAgent, Team};
use crate::models::{Goal, Nano, Person, Run, SubagentKind, Trigger, User};
use crate::services::runner::Progress;
use crate::services::sandbox::{Browser, Sandbox};

/// What a nano's computer can do now.
pub struct Computer {
    browser: Browser,
    has_desktop: bool,
    on_tailnet: bool,
}

impl Computer {
    pub async fn of(nano: &Nano) -> laravel::Result<Self> {
        let sandbox = laravel::resolve::<Sandbox>().await?;

        Ok(Self {
            browser: sandbox.browser().await,
            has_desktop: computers::has_desktop(nano).await?,
            on_tailnet: tailnets::is_connected(nano, &sandbox).await?,
        })
    }

    /// Whether there's something on it to look at. A subagent has no browser of its own.
    pub fn has_screen(&self, run: &Run) -> bool {
        self.has_desktop || self.browser == Browser::Ready && run.subagent_id.is_none()
    }
}

pub struct Kit {
    /// As it is in the run's conversation.
    pub nano: Nano,
    pub gate: Gate,
    pub summarizer: Arc<Summarizer>,
    pub shown: Shown,
    pub thinking: Thinking,
    pub repeats: Repeats,
    earlier: history::Slot,
    pub computer: Computer,
    connections: Connections,
    goal: Option<Goal>,
    team: Option<Team>,
    /// The guest it's for, who gets nothing that the nano has otherwise.
    guest: Option<Visitor>,
    /// The name of the run's person, if the nano has to tell them apart from others.
    working_for: Option<String>,
    kind: SubagentKind,
    in_routine: bool,
    abilities: Abilities,
}

impl Kit {
    pub async fn for_run(
        run: &Run,
        transcript: &Transcript,
        nano: Nano,
        gate: Gate,
        summarizer: Arc<Summarizer>,
        computer: Computer,
        connections: Connections,
    ) -> laravel::Result<Self> {
        let person = Person::from(run);

        Ok(Self {
            working_for: working_for(&nano, run, transcript).await?,
            team: Some(Team::of(&nano, run).await?),
            guest: None,
            in_routine: routine_runs::is_behind(run).await?,
            abilities: Abilities {
                has_logins: !on_heap(|| keychain::usable(&nano, person)).await?.is_empty(),
                has_cards: !on_heap(|| payment_cards::usable(&nano, person)).await?.is_empty(),
                coding: on_heap(|| coding_sessions::for_run(&nano, run)).await?,
                own_computers: on_heap(|| own_computers::for_run(&nano, run)).await?,
                can_search: web_search::is_on_for(person).await?,
                can_draw: making_pictures::is_on_for(person).await?,
                loads_libraries: super::libraries::may_load().await?,
                joins_meetings: meeting_settings::for_person(person).await?.is_some(),
                calls_people: call_settings::for_person(person).await?.is_some(),
                // A run that learns only looks at what it can learn...
                has_history: run.trigger != Trigger::Learning && work_history::for_run(&nano, run).await?.is_some(),
                has_heard: heard::is_any(&nano, person).await?,
                writes_mail: writing::is_allowed().await?,
                mail: match others::for_run(run).await? {
                    Some(inbox) => Some((inbox.clone(), others::address(&inbox, &nano).await?)),
                    None => None,
                },
            },
            kind: subagents::kind_of(run).await?,
            shown: Shown::default(),
            thinking: Thinking::default(),
            repeats: Repeats::default(),
            earlier: history::Slot::default(),
            nano,
            gate,
            summarizer,
            computer,
            connections,
            goal: None,
        })
    }

    /// One with nothing in it but who the guest is. Whatever someone set up for this nano isn't even looked up.
    pub async fn for_guest(run: &Run, nano: Nano, gate: Gate, summarizer: Arc<Summarizer>) -> laravel::Result<Self> {
        let guest = guest_chats::visitor(run.guest_id)
            .await?
            .ok_or_else(|| laravel::abort(404))?;

        Ok(Self {
            guest: Some(guest),
            team: None,
            working_for: None,
            kind: SubagentKind::default(),
            in_routine: false,
            abilities: Abilities {
                can_search: false,
                loads_libraries: super::libraries::may_load().await?,
                ..Abilities::default()
            },
            shown: Shown::default(),
            thinking: Thinking::default(),
            repeats: Repeats::for_guest(),
            earlier: history::Slot::default(),
            nano,
            gate,
            summarizer,
            computer: Computer {
                browser: Browser::Offline,
                has_desktop: false,
                on_tailnet: false,
            },
            connections: Connections::default(),
            goal: None,
        })
    }

    pub fn keeping_at(self, goal: Option<Goal>) -> Self {
        Self { goal, ..self }
    }

    pub fn agent(&self, with: &With, run: &Run, progress: &Progress) -> NanoAgent {
        // Lets the owner's messages join the run between its steps...
        let steering = steering::takes_in(run).then(|| Steering::new(run, progress.announcer()));
        // Whoever asked for work for another nano waits for an answer from that one, and nobody asked for a look back...
        let may_ask = run.exchange_id.is_none() && run.guest_id.is_none() && !run.trigger.looks_back();

        let agent = NanoAgent::new(self.nano.clone(), self.gate.clone(), self.computer.browser)
            .for_guest(self.guest.clone())
            .connected_to(self.connections.clone())
            .cached_by(with.model.caching())
            .taking_in(steering)
            .seeing(with.pictures.clone())
            .continuing(self.shown.clone(), self.thinking.clone(), self.repeats.clone())
            .that_sees(with.can_see)
            .with_desktop(self.computer.has_desktop)
            .on_tailnet(self.computer.on_tailnet)
            .summed_up_by(Arc::clone(&self.summarizer))
            .working_on(self.in_routine, self.earlier.clone())
            .working_for(self.working_for.clone())
            .as_subagent(run.subagent_id)
            .made_for(self.kind)
            .keeping_at(self.goal.clone())
            .asking(may_ask)
            .looking_back(run.trigger == Trigger::Learning)
            .only_reporting(run.trigger == Trigger::WorkReport)
            .with_abilities(self.abilities.clone());

        match &self.team {
            Some(team) => agent.working_with(team.clone()),
            None => agent,
        }
    }

    /// The nano, ready for the next thing in its conversation.
    pub fn begin(&self, with: &With, run: &Run, progress: &Progress) -> ForUser<NanoAgent> {
        self.agent(with, run, progress)
            .for_user((PARTICIPANT, self.nano.id))
            .resume(self.nano.conversation_id.clone())
    }

    /// Go on from what's saved, with nothing new to say.
    pub fn resume(&self, with: &With, run: &Run, progress: &Progress) -> PendingPrompt<NanoAgent> {
        self.agent(with, run, progress)
            .with_messages(Vec::new())
            .conversation(Some(self.nano.conversation_id.clone()), (PARTICIPANT, self.nano.id))
    }

    /// Have a prompt load as much of the conversation as this run may see.
    pub async fn with_history(
        &self,
        prompt: PendingPrompt<NanoAgent>,
        run: &Run,
    ) -> laravel::Result<PendingPrompt<NanoAgent>> {
        let latest = match history::before(&self.nano, run).await? {
            Some(before) => {
                let own = before.own;
                self.earlier.fill(before);
                own
            }
            None => history::latest(&self.nano, run).await?,
        };

        Ok(prompt.max_conversation_messages(latest))
    }
}

async fn working_for(nano: &Nano, run: &Run, transcript: &Transcript) -> laravel::Result<Option<String>> {
    let person = Person::from(run);
    let is_shared = spaces::is_shared(nano.space_id).await? || people::others_wrote(nano, person, transcript).await?;

    Ok(if is_shared {
        Some(User::find_or_fail(person.id()).await?.name)
    } else {
        None
    })
}
