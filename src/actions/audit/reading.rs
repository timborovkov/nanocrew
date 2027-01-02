//! What someone may read in the log, and how it's put into words.
//!
//! Whoever did something sees all of it. A space's owners see what happened there, and of what's private only that it
//! happened. Names are looked up now, for whoever is reading, so nothing here shows more than the app would.

use std::collections::{HashMap, HashSet};

use laravel::db::{Builder, Condition};
use laravel::prelude::*;
use laravel::time::ToSpan;
use laravel::time::civil::Date;
use serde::{Deserialize, Serialize};

use super::calls;
use crate::actions::spaces;
use crate::models::{
    About, Area, AuditEntry, ChatId, CodingWorkplace, Decision, Did, Group, InstallPolicy, List, McpServer,
    ModelConnection, Nano, OwnComputer, Page, PageGuest, PaymentCard, Role, Routine, Run, SavedLogin, Skill,
    SpaceMember, Task, User,
};

/// How many entries the page gets at a time.
pub const PAGE: u64 = 100;

/// How many fit into one file, the newest first.
const MOST_IN_FILE: u64 = 50_000;

/// How many entries have their names looked up at once.
const AT_ONCE: u64 = 500;

/// Which part of the log.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum View {
    /// What someone did, and what nanos did for them.
    #[default]
    Mine,
    /// All of the space they're looking at, for its owners.
    Space,
    /// What's about the whole install and its accounts, for whoever runs it.
    Install,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Filter {
    pub area: Option<Area>,
    pub nano_id: Option<u64>,
    pub user_id: Option<u64>,
    pub decision: Option<Decision>,
    /// The first and the last day, in the timezone of whoever reads it.
    pub from: Option<Date>,
    pub to: Option<Date>,
}

/// Someone who reads the log, with what they may see of it.
pub struct Reader<'a> {
    user: &'a User,
    view: View,
    /// The space they're looking at.
    pub space_id: u64,
    spaces: Vec<u64>,
    may: Vec<View>,
}

/// One entry, in the words of whoever reads it.
#[derive(Debug, Serialize)]
pub struct Line {
    pub id: u64,
    pub at: laravel::time::Timestamp,
    /// The same for lines of one run that say the same, so the page can put those together.
    pub run: Option<u64>,
    pub text: String,
    /// What it was about, if they may know and it still has a name.
    pub things: Vec<String>,
    pub site: Option<String>,
    pub detail: Option<String>,
    pub decision: Option<&'static str>,
    pub refused: bool,
    /// The chat it happened in.
    pub chat: Option<String>,
    #[serde(skip)]
    pub who: String,
    #[serde(skip)]
    pub for_whom: Option<String>,
    #[serde(skip)]
    pub area: &'static str,
}

/// A person or a nano to filter by.
#[derive(Debug, Serialize)]
pub struct Choice {
    id: u64,
    name: String,
}

impl<'a> Reader<'a> {
    /// None if this part isn't for them.
    pub async fn of(user: &'a User, view: View) -> laravel::Result<Option<Self>> {
        let cards = spaces::of(user).await?;
        let spaces = cards.iter().map(|space| space.id).collect();
        let current = spaces::opened_last(user, cards)?;
        let mut may = vec![View::Mine];

        if current.role == Role::Owner {
            may.push(View::Space);
        }

        if user.can(InstallPolicy::manage, ()).await? {
            may.push(View::Install);
        }

        Ok(may.contains(&view).then_some(Self {
            user,
            view,
            space_id: current.id,
            spaces,
            may,
        }))
    }

    pub const fn view(&self) -> View {
        self.view
    }

    /// Whether there can be anything of this kind in this part.
    pub const fn can_hold(&self, area: Area) -> bool {
        let is_installs = matches!(area, Area::Account | Area::Install);

        match self.view {
            View::Mine => true,
            View::Space => !is_installs,
            View::Install => is_installs,
        }
    }

    /// The parts that they may see.
    pub fn views(&self) -> &[View] {
        &self.may
    }

    /// Everything that's theirs to see in this part. Whatever reads the log starts here.
    fn scope(&self) -> Condition {
        match self.view {
            // Whoever left a space sees nothing of it any more, not even what they did there...
            View::Mine => {
                AuditEntry::user_id.eq(self.user.id)
                    & (AuditEntry::space_id.is_null() | AuditEntry::space_id.is_in(self.spaces.clone()))
            }
            View::Space => AuditEntry::space_id.eq(self.space_id),
            View::Install => AuditEntry::space_id.is_null() & AuditEntry::area.is_in([Area::Account, Area::Install]),
        }
    }

    fn query(&self, filter: &Filter, before: Option<u64>) -> laravel::Result<Builder<AuditEntry>> {
        let mut query = AuditEntry::query().filter(self.scope());
        let zone = self.user.zone();
        let start_of = |day: Date| zone.to_ambiguous_timestamp(day.at(0, 0, 0, 0)).compatible();

        if let Some(area) = filter.area {
            query = query.filter(AuditEntry::area.eq(area));
        }

        if let Some(nano_id) = filter.nano_id {
            query = query.filter(AuditEntry::nano_id.eq(nano_id));
        }

        if let Some(user_id) = filter.user_id {
            query = query.filter(AuditEntry::user_id.eq(user_id));
        }

        if let Some(decision) = filter.decision {
            query = query.filter(AuditEntry::decision.eq(decision));
        }

        if let Some(from) = filter.from {
            query = query.filter(AuditEntry::created_at.ge(start_of(from)?));
        }

        if let Some(to) = filter.to {
            let end = start_of(to.checked_add(1.day())?)?;
            query = query.filter(AuditEntry::created_at.lt(end));
        }

        if let Some(before) = before {
            query = query.filter(AuditEntry::id.lt(before));
        }

        Ok(query.order_by(AuditEntry::id.desc()))
    }

    /// The newest entries, or those before one, and whether there are more.
    pub async fn page(&self, filter: &Filter, before: Option<u64>) -> laravel::Result<(Vec<Line>, bool)> {
        let mut entries = self.query(filter, before)?.limit(PAGE + 1).get().await?;
        let has_more = entries.len() as u64 > PAGE;
        entries.truncate(PAGE as usize);

        Ok((self.lines(entries).await?, has_more))
    }

    /// Everything for a file, up to `MOST_IN_FILE`.
    pub async fn all(&self, filter: &Filter) -> laravel::Result<Vec<Line>> {
        let mut lines: Vec<Line> = Vec::new();

        while (lines.len() as u64) < MOST_IN_FILE {
            let before = lines.last().map(|line| line.id);
            let entries = self.query(filter, before)?.limit(AT_ONCE).get().await?;
            let is_last = (entries.len() as u64) < AT_ONCE;
            lines.extend(self.lines(entries).await?);

            if is_last {
                break;
            }
        }

        Ok(lines)
    }

    /// Who there is to filter by. What's someone's own only has them in it.
    pub async fn people(&self) -> laravel::Result<Vec<Choice>> {
        let users = match self.view {
            View::Mine => return Ok(Vec::new()),
            View::Install => User::query().order_by(User::name).get().await?,
            View::Space => {
                let mut ids: HashSet<u64> = SpaceMember::query()
                    .filter(SpaceMember::space_id.eq(self.space_id))
                    .pluck(SpaceMember::user_id)
                    .await?
                    .into_iter()
                    .collect();
                // And those who were here. Whatever else they did is older, so it's gone before this is...
                let gone = AuditEntry::query()
                    .filter(AuditEntry::space_id.eq(self.space_id))
                    .filter(AuditEntry::did.is_in([Did::Left, Did::MemberRemoved]))
                    .get()
                    .await?;
                ids.extend(gone.iter().filter_map(|entry| match entry.did {
                    Did::Left => entry.user_id,
                    _ => entry.about_id,
                }));

                User::query()
                    .filter(User::id.is_in(ids))
                    .order_by(User::name)
                    .get()
                    .await?
            }
        };

        Ok(users
            .iter()
            .map(|user| Choice {
                id: user.id,
                name: user.name.clone(),
            })
            .collect())
    }

    /// The nanos to filter by, also those that are gone.
    pub async fn nanos(&self) -> laravel::Result<Vec<Choice>> {
        let spaces = match self.view {
            View::Mine => self.spaces.clone(),
            View::Space => vec![self.space_id],
            View::Install => return Ok(Vec::new()),
        };
        let nanos = Nano::query()
            .filter(Nano::space_id.is_in(spaces.clone()))
            .order_by(Nano::name)
            .get()
            .await?;
        let gone = AuditEntry::query()
            .filter(AuditEntry::space_id.is_in(spaces))
            .filter(AuditEntry::did.eq(Did::NanoDeleted))
            .order_by(AuditEntry::id)
            .get()
            .await?;
        let here = nanos.iter().map(|nano| Choice {
            id: nano.id,
            name: nano.name.clone(),
        });
        let gone = gone.iter().filter_map(|entry| {
            Some(Choice {
                id: entry.nano_id?,
                name: format!("{} (deleted)", entry.last_name.as_deref()?),
            })
        });

        Ok(here.chain(gone).collect())
    }

    async fn lines(&self, entries: Vec<AuditEntry>) -> laravel::Result<Vec<Line>> {
        let names = Names::of(self, &entries).await?;

        Ok(entries.iter().map(|entry| self.line(entry, &names)).collect())
    }

    /// Whether they may only know that it happened.
    fn is_hidden(&self, entry: &AuditEntry) -> bool {
        entry.is_private && entry.user_id != Some(self.user.id)
    }

    fn line(&self, entry: &AuditEntry, names: &Names) -> Line {
        let is_hidden = self.is_hidden(entry);
        let person = entry.user_id.map(|id| names.person(id));
        let guest = entry.guest_id.map(|id| names.guest(id));
        let nano = entry.nano_id.map(|id| names.nano(id));
        let refused = entry.decision.is_some_and(|decision| !decision.let_through());
        let is_nanos = entry.did == Did::UsedTool;

        let (who, for_whom, text) = if is_nanos {
            let who = nano.clone().unwrap_or_else(|| "A nano".to_owned());
            let words = entry
                .tool
                .as_deref()
                .and_then(calls::words)
                .map_or(calls::other_words(entry.about), |(_, words)| words);
            let did = match refused {
                true => format!("wanted to {}", calls::wanted(words)),
                false => words.to_owned(),
            };
            let for_whom = guest.or(person);
            let whose = match &for_whom {
                // All of it is for them...
                Some(_) if self.view == View::Mine && entry.guest_id.is_none() => String::new(),
                Some(name) => format!(" for {name}"),
                None => String::new(),
            };
            let text = format!("{who} {did}{whose}");

            (who, for_whom, text)
        } else {
            let who = guest
                .or(person)
                .unwrap_or_else(|| "Someone at the server’s command line".to_owned());
            let text = format!("{who} {}", entry.did.words());

            (who, None, text)
        };

        let mut things = Vec::new();

        if !is_hidden {
            // A connected tool is under the server's own name for it, and the app comes after that...
            if is_nanos && entry.about == Some(About::Connection) {
                things.extend(entry.tool.clone());
            }

            things.extend(names.thing(entry));
        }

        if !is_nanos {
            things.extend(entry.last_name.clone().or(nano));
        }

        Line {
            id: entry.id,
            at: entry.created_at,
            run: entry.run_id,
            text,
            things,
            site: entry.site.clone().filter(|_| !is_hidden),
            detail: entry.detail.clone().filter(|_| !is_hidden),
            decision: entry.decision.map(Decision::label),
            refused,
            chat: entry
                .run_id
                .filter(|_| !is_hidden)
                .and_then(|id| names.chats.get(&id).cloned()),
            who,
            for_whom,
            area: entry.area.label(),
        }
    }
}

/// What the numbers in some entries stand for, as far as whoever reads them may know.
struct Names {
    people: HashMap<u64, String>,
    guests: HashMap<u64, String>,
    nanos: HashMap<u64, String>,
    chats: HashMap<u64, String>,
    /// By kind and number, and for what belongs to a space also by which one.
    things: HashMap<(About, u64, Option<u64>), String>,
}

impl Names {
    async fn of(reader: &Reader<'_>, entries: &[AuditEntry]) -> laravel::Result<Self> {
        let about = |kind: About| -> HashSet<u64> {
            entries
                .iter()
                .filter(|entry| entry.about == Some(kind) && !reader.is_hidden(entry))
                .filter_map(|entry| entry.about_id)
                .collect()
        };
        let spaces = match reader.view {
            View::Mine => reader.spaces.clone(),
            View::Space => vec![reader.space_id],
            View::Install => Vec::new(),
        };
        let me = reader.user.id;
        let mut things = HashMap::new();

        let pages = Page::query().filter(Page::id.is_in(about(About::Page))).get().await?;
        let routines = Routine::query()
            .filter(Routine::id.is_in(about(About::Routine)))
            .get()
            .await?;
        let makers: HashSet<u64> = pages
            .iter()
            .map(|page| page.nano_id)
            .chain(routines.iter().map(|routine| routine.nano_id))
            .collect();
        let space_of: HashMap<u64, u64> = Nano::query()
            .filter(Nano::id.is_in(makers))
            .get()
            .await?
            .iter()
            .map(|nano| (nano.id, nano.space_id))
            .collect();

        for page in &pages {
            let space_id = space_of.get(&page.nano_id).copied();
            things.insert((About::Page, page.id, space_id), page.title.clone());
        }

        for routine in &routines {
            let space_id = space_of.get(&routine.nano_id).copied();
            things.insert((About::Routine, routine.id, space_id), routine.name.clone());
        }

        for group in Group::query()
            .filter(Group::id.is_in(about(About::Group)))
            .get()
            .await?
        {
            things.insert((About::Group, group.id, Some(group.space_id)), group.name.clone());
        }

        for list in List::query().filter(List::id.is_in(about(About::List))).get().await? {
            things.insert((About::List, list.id, Some(list.space_id)), list.name.clone());
        }

        let numbers: Vec<u32> = about(About::Task)
            .into_iter()
            .filter_map(|number| number.try_into().ok())
            .collect();
        for task in Task::query()
            .filter(Task::space_id.is_in(spaces.clone()))
            .filter(Task::number.is_in(numbers))
            .get()
            .await?
        {
            things.insert(
                (About::Task, task.number.into(), Some(task.space_id)),
                task.title.clone(),
            );
        }

        // These are only someone's own, so nobody else hears what they're called...
        macro_rules! own {
            ($($model:ident: $about:ident, $name:expr;)*) => {
                $(
                    for thing in $model::query()
                        .filter($model::user_id.eq(me))
                        .filter($model::id.is_in(about(About::$about)))
                        .get()
                        .await?
                    {
                        let name: fn(&$model) -> String = $name;
                        things.insert((About::$about, thing.id, None), name(&thing));
                    }
                )*
            };
        }
        own! {
            Skill: Skill, |skill| skill.name.clone();
            McpServer: Connection, |server| server.name.clone();
            SavedLogin: SavedLogin, |login| login.site.clone();
            PaymentCard: PaymentCard, |card| card.name.clone();
            CodingWorkplace: Workplace, |workplace| workplace.name.clone();
            OwnComputer: OwnComputer, |computer| computer.name.clone();
            ModelConnection: ModelConnection, |connection| connection.provider.label().to_owned();
        }

        let mut nano_ids: HashSet<u64> = entries.iter().filter_map(|entry| entry.nano_id).collect();
        nano_ids.extend(about(About::Nano));
        let here = Nano::query()
            .filter(Nano::id.is_in(nano_ids.clone()))
            .filter(Nano::space_id.is_in(spaces.clone()))
            .get()
            .await?;
        let mut nanos: HashMap<u64, String> = here.iter().map(|nano| (nano.id, nano.name.clone())).collect();
        let gone: Vec<u64> = nano_ids.into_iter().filter(|id| !nanos.contains_key(id)).collect();

        if !gone.is_empty() {
            for entry in AuditEntry::query()
                .filter(AuditEntry::space_id.is_in(spaces.clone()))
                .filter(AuditEntry::did.eq(Did::NanoDeleted))
                .filter(AuditEntry::nano_id.is_in(gone))
                .get()
                .await?
            {
                nanos.extend(entry.nano_id.zip(entry.last_name.clone()));
            }
        }

        let guest_ids: HashSet<u64> = entries
            .iter()
            .filter_map(|entry| entry.guest_id)
            .chain(about(About::Guest))
            .collect();
        let guests = PageGuest::query().filter(PageGuest::id.is_in(guest_ids)).get().await?;

        let user_ids: HashSet<u64> = entries
            .iter()
            .filter_map(|entry| entry.user_id)
            .chain(about(About::User))
            .collect();
        let users = User::query().filter(User::id.is_in(user_ids)).get().await?;

        let run_ids: HashSet<u64> = entries.iter().filter_map(|entry| entry.run_id).collect();
        let mut chats = HashMap::new();
        for run in Run::query().filter(Run::id.is_in(run_ids)).get().await? {
            // What guests write has no page of its own, only their artifact...
            let chat = match run.chat() {
                ChatId::Guest(id) => guests
                    .iter()
                    .find(|guest| guest.id == id)
                    .map(|guest| format!("/pages/{}", guest.page_id)),
                chat => here.iter().any(|nano| nano.id == run.nano_id).then(|| chat.path()),
            };
            chats.extend(chat.map(|chat| (run.id, chat)));
        }

        Ok(Self {
            people: users.iter().map(|user| (user.id, user.name.clone())).collect(),
            guests: guests.iter().map(|guest| (guest.id, guest.name.clone())).collect(),
            nanos,
            chats,
            things,
        })
    }

    fn person(&self, id: u64) -> String {
        self.people
            .get(&id)
            .cloned()
            .unwrap_or_else(|| format!("Deleted account {id}"))
    }

    fn guest(&self, id: u64) -> String {
        self.guests
            .get(&id)
            .map_or_else(|| format!("Guest {id}"), |name| format!("{name} (guest)"))
    }

    fn nano(&self, id: u64) -> String {
        self.nanos.get(&id).cloned().unwrap_or_else(|| format!("Nano {id}"))
    }

    fn thing(&self, entry: &AuditEntry) -> Option<String> {
        let (about, id) = entry.about.zip(entry.about_id)?;

        match about {
            About::User => Some(self.person(id)),
            About::Guest => Some(self.guest(id)),
            // A nano can name any number, and nobody should learn which there are elsewhere...
            About::Nano => self.nanos.get(&id).cloned(),
            About::Page | About::Routine | About::Group | About::List | About::Task => {
                self.things.get(&(about, id, entry.space_id)).cloned()
            }
            _ => self.things.get(&(about, id, None)).cloned(),
        }
    }
}
