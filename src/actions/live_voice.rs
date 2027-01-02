//! Talking with a nano through a voice model that listens and speaks at the same time. The model only has the
//! conversation. What someone asks for goes to the nano in their own words, like any message, and what comes of
//! it goes back to be spoken.

use std::collections::{HashMap, HashSet};
use std::fmt::Write;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use laravel::ai::Role as By;
use laravel::container::singleton;
use laravel::model::{create, update};
use laravel::task;
use laravel::time::Timestamp;
use serde::Serialize;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::mpsc::{Receiver, Sender, UnboundedReceiver, channel, unbounded_channel};
use tokio::time::{Instant, interval, timeout};

use super::devices::{self, Login};
use super::messaging::answers;
use super::models::{self, ModelGroup};
use super::transcripts::{Entry, Transcript};
use super::{approvals, delegation, groups, people, routines, runs, spaces, spending, voice};
use crate::ai::chosen_model;
use crate::models::{
    ListedModel, ModelConnection, Nano, Person, Provider, Purpose, Run, RunStatus, Trigger, UsageRecord, User,
    VoiceChoice,
};
use crate::services::feed::{Feed, FeedEvent};
use crate::services::voice::live::{self, End, News, Note, Page, Role, ToPage, Way};
use crate::services::voice::realtime::{self, Session, Setup, Sound};

const CONNECT_FOR: Duration = Duration::from_secs(20);
/// How often to look at the work again, in case nothing said that it changed.
const LOOK_EVERY: Duration = Duration::from_secs(15);
/// How often to compare what it costs with their limit.
const COUNT_EVERY: Duration = Duration::from_secs(30);
/// How much of the chat the voice model gets, and how much of the talk the nano does.
const RECENT: usize = 6;
const RECENT_CHARS: usize = 800;
const MOST_TALK_CHARS: usize = 4_000;
const MOST_NEWS: usize = 16;

const NOT_THERE: &str = "The voice model couldn’t be reached. Try again.";
const LOST: &str = "The connection to the voice model was lost. Start again to go on.";
const GONE: &str = "The model you picked for voice chat is gone. Pick another one in Settings, under Voice.";

/// The model that talks, and who runs it.
#[derive(Clone, Serialize)]
pub struct LiveModel {
    /// Changes when their voice would go somewhere else, or through another account.
    pub id: String,
    pub label: String,
    pub model: String,
    pub name: String,
    pub connection_id: u64,
}

/// What the pages need to know about it.
#[derive(Serialize)]
pub struct Card {
    /// Empty unless they picked one. Voice chat then uses the models that listen and read.
    pub model: Option<LiveModel>,
    /// The one they picked, if its connection is gone.
    pub gone: Option<String>,
    /// Whether they know where their voice goes with it.
    pub told: bool,
}

pub(super) fn card(choice: Option<&VoiceChoice>, connections: &[ModelConnection]) -> Card {
    let model = picked(choice, connections).map(|(model, _)| model);
    let told = choice.and_then(|choice| choice.live_told.as_ref());

    Card {
        told: model.as_ref().is_some_and(|model| told == Some(&model.id)),
        gone: choice
            .and_then(|choice| choice.live_model.clone())
            .filter(|_| model.is_none()),
        model,
    }
}

fn picked<'a>(
    choice: Option<&VoiceChoice>,
    connections: &'a [ModelConnection],
) -> Option<(LiveModel, &'a ModelConnection)> {
    let (id, model) = choice.and_then(|choice| choice.live_connection_id.zip(choice.live_model.clone()))?;
    let connection = connections
        .iter()
        .find(|connection| connection.id == id && can(connection.provider))?;
    // Two at the same provider differ in it...
    let label = models::group(connections)
        .into_iter()
        .find(|group| group.connection_id == id)
        .map(|group| group.label)
        .unwrap_or_default();

    Some((
        LiveModel {
            id: format!("live/{id}/{model}"),
            label,
            name: name_of(&model).unwrap_or(&model).to_owned(),
            model,
            connection_id: id,
        },
        connection,
    ))
}

/// Whether models that talk can be used through this provider.
pub fn can(provider: Provider) -> bool {
    provider == Provider::OpenRouter
}

/// What people call one of the models, if it's one of them.
pub fn name_of(model: &str) -> Option<&'static str> {
    realtime::MODELS
        .iter()
        .find_map(|(id, name)| (*id == model).then_some(*name))
}

/// The models to choose from, by connection.
pub async fn choices(user_id: u64) -> laravel::Result<Vec<ModelGroup>> {
    let connections = models::connections(user_id).await?;
    let able = connections
        .iter()
        .zip(models::group(&connections))
        .filter(|(connection, _)| can(connection.provider));

    Ok(able
        .map(|(_, group)| ModelGroup {
            models: realtime::MODELS
                .iter()
                .map(|(id, name)| ListedModel {
                    id: (*id).to_owned(),
                    name: (*name).to_owned(),
                    ..ListedModel::default()
                })
                .collect(),
            ..group
        })
        .collect())
}

/// Pick the model that talks, or none.
pub async fn pick(user: &User, login: &Login, model: Option<(u64, String)>) -> laravel::Result<()> {
    let (connection_id, model) = model.unzip();

    login
        .transaction(async || {
            let mut choice = voice::ensure(user).await?;

            // The page they pick it on says where their voice goes then...
            update!(choice {
                live_told: connection_id
                    .zip(model.as_ref())
                    .map(|(id, model)| format!("live/{id}/{model}")),
                live_connection_id: connection_id,
                live_model: model,
            })
            .await
        })
        .await
}

/// The talks that are open here, by person. Someone has one at a time.
#[derive(Clone, Default)]
pub struct LiveTalks {
    open: Arc<Mutex<Open>>,
}

type Open = HashMap<u64, Opened>;

struct Opened {
    /// So that one that ends doesn't take the next one off the list.
    number: u64,
    by_phone: bool,
    news: Sender<News>,
}

struct Place {
    talks: LiveTalks,
    person: Person,
    number: u64,
}

impl LiveTalks {
    /// Whichever they had before ends.
    fn begin(&self, person: Person, by_phone: bool, news: Sender<News>) -> Place {
        let mut open = self.lock();
        let before = open.remove(&person.id());
        let number = before.as_ref().map_or(0, |before| before.number + 1);

        if let Some(before) = before {
            // It may just be ending...
            let _ = before.news.try_send(News::Stop(
                "You started another voice chat, so this one ended.".to_owned(),
            ));
        }

        open.insert(person.id(), Opened { number, by_phone, news });
        drop(open);

        Place {
            talks: self.clone(),
            person,
            number,
        }
    }

    /// End whatever they have, because they can't call any more.
    pub fn end_call(&self, person: Person) {
        if let Some(open) = self.lock().get(&person.id()).filter(|open| open.by_phone) {
            let _ = open
                .news
                .try_send(News::Stop("Calling your nano was turned off.".to_owned()));
        }
    }

    fn lock(&self) -> MutexGuard<'_, Open> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut open = self.talks.lock();

        if open
            .get(&self.person.id())
            .is_some_and(|open| open.number == self.number)
        {
            open.remove(&self.person.id());
        }
    }
}

#[singleton]
async fn live_talks() -> laravel::Result<LiveTalks> {
    Ok(LiveTalks::default())
}

/// Someone who talks with a nano, and the model that speaks for it.
#[derive(Clone)]
pub struct Talker {
    pub user: User,
    pub login: Login,
    pub nano: Nano,
    pub model: LiveModel,
    pub provider: Provider,
    /// They called, so they see nothing. What they ask for is always checked, as with everything that comes over
    /// the phone network.
    pub by_phone: bool,
    /// The longest it may take, if it isn't as long as the model can.
    pub most: Option<Duration>,
}

/// Someone who may talk with their nano, and the key for the voice.
pub struct Caller {
    talker: Talker,
    key: String,
}

/// Connect someone to the voice model until they're done. `told` is where they've just read that their voice goes.
pub async fn connect(user: User, login: Login, nano: Nano, told: Option<&str>, page: &mut Page) -> laravel::Result<()> {
    let problem = match prepare(user, login, nano, told).await? {
        Ok((talker, key)) => {
            let briefing = briefing(&talker).await?;
            let setup = Setup {
                model: &talker.model.model,
                instructions: &briefing,
                tools: live::tools(),
                sound: Sound::Clear,
            };

            match timeout(CONNECT_FOR, realtime::open(&key, &setup)).await {
                Ok(Some(session)) => carry(talker, page, session).await?,
                _ => Some(NOT_THERE.to_owned()),
            }
        }
        Err(problem) => Some(problem),
    };

    // If they're gone, there's nobody to tell...
    let _ = page.says.send(ToPage::End { problem }).await;

    Ok(())
}

/// Look whether someone who called can talk, or say why not. They get the model they talk with in the app, if they
/// picked one.
pub async fn on_the_phone(
    user: User,
    nano: Nano,
    connection: &ModelConnection,
    key: String,
    usual: &str,
    most: Duration,
) -> laravel::Result<Result<Caller, String>> {
    let choice = voice::saved(user.id).await?;
    let model = choice
        .filter(|choice| choice.live_connection_id == Some(connection.id))
        .and_then(|choice| choice.live_model)
        .unwrap_or_else(|| usual.to_owned());

    if let Some(hold) = spending::before_asking((&user).into(), Some(nano.id), Some(connection.provider)).await? {
        return Ok(Err(hold.reason().into_owned()));
    }

    Ok(Ok(Caller {
        key,
        talker: Talker {
            user,
            login: Login::without_device(),
            nano,
            model: LiveModel {
                id: format!("live/{}/{model}", connection.id),
                label: connection.provider.label().to_owned(),
                name: name_of(&model).unwrap_or(&model).to_owned(),
                model,
                connection_id: connection.id,
            },
            provider: connection.provider,
            by_phone: true,
            most: Some(most),
        },
    }))
}

/// Have the nano speak with someone who called, until that's over.
pub async fn answer(Caller { talker, key }: Caller, phone: &mut Page) -> laravel::Result<()> {
    let briefing = briefing(&talker).await?;
    let setup = Setup {
        model: &talker.model.model,
        instructions: &briefing,
        tools: live::tools(),
        sound: Sound::Phone,
    };

    if let Ok(Some(session)) = timeout(CONNECT_FOR, realtime::open(&key, &setup)).await {
        carry(talker, phone, session).await?;
    }

    let _ = phone.says.send(ToPage::End { problem: None }).await;

    Ok(())
}

/// Look whether they can talk, and with what.
async fn prepare(
    user: User,
    login: Login,
    nano: Nano,
    told: Option<&str>,
) -> laravel::Result<Result<(Talker, String), String>> {
    let choice = voice::saved(user.id).await?;
    let connections = models::connections(user.id).await?;
    let Some((model, connection)) = picked(choice.as_ref(), &connections) else {
        return Ok(Err(GONE.to_owned()));
    };

    if nano.archived_at.is_some() {
        return Ok(Err("This nano is archived. Restore it first.".to_owned()));
    }

    if told == Some(model.id.as_str()) {
        login
            .transaction(async || {
                let mut choice = voice::ensure(&user).await?;

                update!(choice {
                    live_told: Some(model.id.clone())
                })
                .await
            })
            .await?;
    } else if choice.and_then(|choice| choice.live_told).as_ref() != Some(&model.id) {
        return Ok(Err(
            "Your voice goes somewhere else now. Start the voice chat again to see where.".to_owned(),
        ));
    }

    let provider = connection.provider;

    if let Some(hold) = spending::before_asking((&user).into(), Some(nano.id), Some(provider)).await? {
        return Ok(Err(hold.reason().into_owned()));
    }

    let key = match chosen_model::access(connection).await? {
        Ok(access) => access.key,
        Err(refusal) => return Ok(Err(refusal.message)),
    };

    Ok(key.ok_or_else(|| GONE.to_owned()).map(|key| {
        let talker = Talker {
            user,
            login,
            nano,
            model,
            provider,
            by_phone: false,
            most: None,
        };

        (talker, key)
    }))
}

/// What the voice model has to know before anyone speaks.
async fn briefing(
    Talker {
        user, nano, by_phone, ..
    }: &Talker,
) -> laravel::Result<String> {
    let now = laravel::now()
        .timestamp()
        .to_zoned_datetime(routines::zone(user).await?);

    Ok(live::instructions(&Role {
        name: &nano.name,
        role: &nano.role,
        job: &nano.job,
        person: &user.name,
        now: &now,
        chat: &recent(nano, user.into()).await?,
        by_phone: *by_phone,
    }))
}

/// The last things that this person and the nano wrote to each other, as their chat shows them.
async fn recent(nano: &Nano, person: Person) -> laravel::Result<Vec<(bool, String)>> {
    let transcript = Transcript::load(nano).await?;
    let writers = people::writers(&transcript.every_run()).await?;
    let entries = transcript.entries(person, &writers, &HashMap::new(), &HashMap::new(), &HashMap::new(), &[]);
    let mut recent: Vec<_> = entries
        .into_iter()
        .rev()
        .filter_map(|entry| match entry {
            Entry::Said {
                by,
                text,
                trigger,
                writer: None,
                exchange_id: None,
                forwarded: false,
                ..
            } if !text.trim().is_empty() && (by == By::Assistant || trigger == Trigger::Message) => {
                Some((by == By::Assistant, text.chars().take(RECENT_CHARS).collect()))
            }
            _ => None,
        })
        .take(RECENT)
        .collect();
    recent.reverse();

    Ok(recent)
}

/// Have the talk until it's over. Returns what went wrong, for the person.
///
/// For a test too, with a session over anything.
pub async fn carry<S: AsyncRead + AsyncWrite + Unpin>(
    talker: Talker,
    page: &mut Page,
    mut session: Session<S>,
) -> laravel::Result<Option<String>> {
    let (tell, mut news): (_, Receiver<News>) = channel(MOST_NEWS);
    let _place = laravel::resolve::<LiveTalks>()
        .await?
        .begin((&talker.user).into(), talker.by_phone, tell.clone());
    let allowed = until_not_allowed(&talker, tell.clone());
    let way = Way {
        greets: talker.by_phone,
        most: talker.most.unwrap_or_else(|| Way::default().most),
    };
    let (notes, written) = unbounded_channel();
    // Its own task, so that what the database does never holds up the sound...
    let desk = task::spawn(async move { Desk::new(talker, tell).await?.work(written).await });
    let end = tokio::select! {
        end = live::talk(page, &mut session, &mut news, &notes, way) => end,
        failed = allowed => return Err(failed),
    };
    // Nobody reads the news any more, so nothing waits for room there...
    drop((notes, news));
    desk.await??;

    Ok(match end {
        End::Done | End::Left => None,
        End::Nobody => Some("The voice chat ended, because nobody said anything for a while.".to_owned()),
        End::TimeUp => {
            Some("A voice chat can take an hour at most, so it ended. You can start another one.".to_owned())
        }
        End::NoVoice => Some(LOST.to_owned()),
        End::Told(why) => Some(why),
    })
}

/// End the talk once they may not have it any more. This only returns if that can't be told.
fn until_not_allowed(talker: &Talker, tell: Sender<News>) -> impl Future<Output = laravel::Error> + Send + use<> {
    let person = Person::from(&talker.user);
    let left = spaces::until_they_leave(person, talker.nano.space_id);
    let logged_out = devices::until_logged_out(person, talker.login.device_id());

    async move {
        let why = tokio::select! {
            left = left => left.map(|()| "You can’t use this nano any more."),
            ended = logged_out => ended.map(|()| "You were signed out, so the voice chat ended."),
        };

        match why {
            Ok(why) => {
                let _ = tell.send(News::Stop(why.to_owned())).await;

                std::future::pending().await
            }
            Err(error) => error,
        }
    }
}

/// Gives the nano its work during a talk, and says what comes of it.
struct Desk {
    talker: Talker,
    person: Person,
    news: Sender<News>,
    /// The messages that aren't answered yet, by their runs.
    open: Vec<u64>,
    /// The runs whose end was told already, and the messages that wait for a yes.
    told: HashSet<u64>,
    waits: HashSet<u64>,
    /// What was said in the talk since the nano last got some of it.
    before: String,
    /// Whether the voice model may have seen a stranger's words.
    outside: bool,
    started: Instant,
    counted: Option<Instant>,
    record: Option<UsageRecord>,
}

impl Desk {
    async fn new(talker: Talker, news: Sender<News>) -> laravel::Result<Self> {
        Ok(Self {
            person: (&talker.user).into(),
            outside: talker.by_phone || approvals::has_outside_content(&talker.nano).await?,
            talker,
            news,
            open: Vec::new(),
            told: HashSet::new(),
            waits: HashSet::new(),
            before: String::new(),
            started: Instant::now(),
            counted: None,
            record: None,
        })
    }

    async fn work(mut self, mut notes: UnboundedReceiver<Note>) -> laravel::Result<()> {
        let done = self.follow(&mut notes).await;

        // Whatever went wrong, it has cost something...
        self.count(None).await?;

        if let Some(record) = &self.record {
            laravel::resolve::<Feed>().await?.person_changed(record);
        }

        if done.is_err() {
            self.tell(News::Stop(
                "Something went wrong on our side, so the voice chat ended.".to_owned(),
            ))
            .await;
        }

        done
    }

    async fn follow(&mut self, notes: &mut UnboundedReceiver<Note>) -> laravel::Result<()> {
        let nano_id = self.talker.nano.id;
        let mut events = laravel::resolve::<Feed>().await?.subscribe();
        let mut look = interval(LOOK_EVERY);

        loop {
            tokio::select! {
                note = notes.recv() => match note {
                    Some(note) => self.take(note).await?,
                    None => return Ok(()),
                },
                event = events.recv() => match event {
                    Ok(heard) if matches!(heard.event, FeedEvent::Changed { nano_id: id } if id == nano_id) => {
                        self.look().await?;
                    }
                    Err(RecvError::Lagged(_)) => self.look().await?,
                    Ok(_) => {}
                    Err(RecvError::Closed) => return Ok(()),
                },
                _ = look.tick() => self.look().await?,
            }
        }
    }

    async fn tell(&self, news: News) {
        // The talk may be over...
        let _ = self.news.send(news).await;
    }

    async fn take(&mut self, note: Note) -> laravel::Result<()> {
        match note {
            Note::Asks { words, understood } => self.hand_over(&words, &understood).await,
            Note::Chatted { words, answer } => {
                self.add(false, &words);
                self.add(true, &answer);

                Ok(())
            }
            Note::Cost(cost) => {
                self.count(Some(cost)).await?;

                if self.counted.is_none_or(|at| at.elapsed() > COUNT_EVERY) {
                    self.counted = Some(Instant::now());
                    let nano_id = Some(self.talker.nano.id);
                    let hold = spending::before_asking(self.person, nano_id, Some(self.talker.provider)).await?;

                    if let Some(hold) = hold {
                        self.tell(News::Stop(hold.reason().into_owned())).await;
                    }
                }

                Ok(())
            }
        }
    }

    fn add(&mut self, by_nano: bool, text: &str) {
        if !text.is_empty() {
            let who = if by_nano { "you" } else { "them" };
            // Never fails, because it's only memory...
            let _ = writeln!(self.before, "<{who}>{}</{who}>", text.replace('<', "&lt;"));
        }
    }

    /// The nano gets what they said as their message. What the voice model said or made of it only goes along to
    /// understand it.
    async fn hand_over(&mut self, words: &str, understood: &str) -> laravel::Result<()> {
        if !understood.is_empty() {
            let _ = writeln!(
                self.before,
                "<understood>{}</understood>",
                understood.replace('<', "&lt;")
            );
        }

        let talk = std::mem::take(&mut self.before);
        let too_long = talk.chars().count().saturating_sub(MOST_TALK_CHARS);
        let talk: String = talk.chars().skip(too_long).collect();
        self.outside |= approvals::has_outside_content(&self.talker.nano).await?;

        let queued = runs::enqueue_talked(&self.talker.nano, self.person, words, &talk, self.outside).await;

        match queued {
            Ok(run) => self.open.push(run.id),
            Err(error) if error.status().is_client_error() => {
                self.tell(News::Failed(error.to_string())).await;
            }
            Err(error) => return Err(error),
        }

        self.look().await
    }

    /// See what came of everything they asked for.
    async fn look(&mut self) -> laravel::Result<()> {
        if self.open.is_empty() {
            return Ok(());
        }

        let mut open = Vec::new();

        for id in std::mem::take(&mut self.open) {
            if self.goes_on(id).await? {
                open.push(id);
            }
        }

        self.open = open;
        self.tell(News::Working(!self.open.is_empty())).await;

        Ok(())
    }

    /// Say what's new about one of them, and whether there's more to come.
    async fn goes_on(&mut self, id: u64) -> laravel::Result<bool> {
        let Some(asked) = Run::find(id).await? else {
            return Ok(false);
        };
        let joined = match asked.joined.filter(|_| asked.status == RunStatus::Steered) {
            Some(id) => Run::find(id).await?,
            None => None,
        };
        let work = joined.unwrap_or(asked);
        // What the nano asked another for comes back in a later one...
        let runs = Run::query()
            .filter(Run::nano_id.eq(self.talker.nano.id))
            .filter(Run::chain.eq(work.chain.as_str()))
            .filter(Run::id.ge(work.id))
            .filter(Run::exchange_id.is_null())
            .filter(Run::group_id.is_null())
            .filter(Run::nanos_own())
            .order_by(Run::id.asc())
            .get()
            .await?;
        let mut is_open = false;

        for run in runs {
            let news = match run.status {
                RunStatus::Queued | RunStatus::Running => {
                    is_open = true;

                    continue;
                }
                RunStatus::Waiting => {
                    is_open = true;

                    if !run.waits_in.is_some_and(|message| self.waits.insert(message)) {
                        continue;
                    }

                    News::Waits
                }
                RunStatus::Steered => continue,
                _ if !self.told.insert(run.id) => continue,
                RunStatus::Completed => News::Done(self.last_words(run.id).await?),
                RunStatus::Stopped => News::Failed("They stopped it in the chat.".to_owned()),
                RunStatus::Failed => News::Failed(run.error.unwrap_or_else(|| "Nobody knows why.".to_owned())),
            };

            self.outside |= approvals::has_outside_content(&self.talker.nano).await?;
            self.tell(news).await;
        }

        Ok(is_open || delegation::goes_on(&work.chain).await?)
    }

    async fn last_words(&self, run_id: u64) -> laravel::Result<String> {
        let words = answers::last_words(&self.talker.nano, run_id).await?;
        // Nobody may be looking at the chat...
        let laid_out = answers::laid_out(&self.talker.nano, run_id, 0).await?.into_iter();
        let told: Vec<_> = laid_out
            .map(|said| said.content)
            .chain(words.filter(|words| !groups::is_pass(words)))
            .collect();

        Ok(if told.is_empty() {
            "It's done, and there's nothing to add.".to_owned()
        } else {
            told.join("\n\n")
        })
    }

    /// Write down what the voice model costs, as it goes on, so that a limit counts it.
    async fn count(&mut self, cost: Option<f64>) -> laravel::Result<()> {
        let seconds = u32::try_from(self.started.elapsed().as_secs()).ok();

        if let Some(record) = &mut self.record {
            let cost = cost.or(record.cost);

            return update!(record {
                seconds: seconds,
                cost: cost
            })
            .await;
        }

        let Talker {
            nano, model, provider, ..
        } = &self.talker;
        let record = create!(UsageRecord {
            user_id: self.person.id(),
            nano_id: Some(nano.id),
            nano_name: nano.name.clone(),
            connection_id: Some(model.connection_id),
            provider: Some(*provider),
            model: model.model.clone(),
            asked_model: model.model.clone(),
            purpose: Purpose::Talk,
            input_tokens: 0_u64,
            cached_tokens: 0_u64,
            cache_write_tokens: 0_u64,
            output_tokens: 0_u64,
            seconds: seconds,
            characters: None::<u32>,
            cost: cost,
            // The price list only knows tokens...
            price_after: None::<Timestamp>,
        })
        .await?;
        self.record = Some(record);

        Ok(())
    }
}
