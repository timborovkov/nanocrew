//! What nanos used, and what that costs.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, PoisonError};

use laravel::ai::{BoxedMiddleware, StepResponse, middleware_fn};
use laravel::db::{self, FromRow, col};
use laravel::model::create;
use laravel::prelude::*;
use laravel::task;
use laravel::time::civil::Date;
use laravel::time::tz::Offset;
use laravel::time::{Timestamp, ToSpan};
use serde::Serialize;
use tokio::task::JoinHandle;

use crate::actions::{expiries, spaces, spending};
use crate::ai::{RunFailure, chosen_model};
use crate::models::{ModelConnection, Nano, Person, Provider, Purpose, UsageRecord, User};
use crate::services::ai_traces::Trace;
use crate::services::feed::Feed;
use crate::services::prices::{self, Prices};
use crate::services::providers::{self, Allowance};

static SAVING: Mutex<Vec<JoinHandle<()>>> = Mutex::new(Vec::new());

/// How many answers to price at once.
const BATCH: u64 = 500;
/// How long a new model may take to get on the price list.
const KEEP_TRYING_DAYS: i64 = 14;

/// Who a model works for, and through which connection.
#[derive(Clone)]
pub struct Meter {
    /// Whose use it is, which isn't always the nano's owner.
    pub person: Person,
    /// The nano it's for, if there's one.
    pub nano_id: Option<u64>,
    pub nano_name: String,
    pub purpose: Purpose,
    /// The connection it goes through, unless it's the server's own key.
    pub connection: Option<(u64, Provider)>,
    /// Which of that connection's keys it is, if it has one.
    pub key_version: Option<String>,
}

impl Meter {
    /// Ask only while its person's limits allow it, and write down every answer. That happens before its tools
    /// run, so stopping a nano halfway through a command doesn't lose what it already used. The trace is for
    /// whoever set up a service for them.
    pub fn middleware(self, trace: Option<Trace>) -> BoxedMiddleware {
        middleware_fn(move |step, next| {
            let meter = self.clone();
            let asked = step.model.clone();
            let trace = trace.clone();

            async move {
                let provider = match meter.connection {
                    Some((_, provider)) => Some(provider),
                    None => chosen_model::main_server_provider(),
                };

                if let Some(hold) = spending::before_asking(meter.person, meter.nano_id, provider).await? {
                    return Err(RunFailure::held(&hold).into());
                }

                let traced = trace.map(|trace| trace.ask(&step));
                let asking = next.run(step);
                let answer = match provider {
                    // It sets its own limit, and may have to renew a sign-in on the way...
                    Some(Provider::ChatGpt) => asking.await,
                    _ => providers::patiently(asking).await,
                };
                let answer = match answer {
                    Ok(answer) => answer,
                    Err(error) => {
                        if let Some(traced) = traced {
                            traced.failed(&error);
                        }

                        meter.look_at(&error).await;

                        return Err(error);
                    }
                };

                Ok(answer.on_complete(move |response| {
                    write_down(meter.record(asked, response));

                    if let Some(traced) = traced {
                        traced.answered(response);
                    }
                }))
            }
        })
    }

    /// Remember it if the provider doesn't take the key, so the next run doesn't try one that's over.
    async fn look_at(&self, error: &laravel::Error) {
        let (Some((id, provider)), Some(version)) = (self.connection, &self.key_version) else {
            return;
        };

        // A sign-in to ChatGPT is renewed first, and that finds out...
        if provider != Provider::ChatGpt {
            Box::pin(expiries::failed(
                id,
                version,
                chosen_model::key_trouble(error, provider),
            ))
            .await;
        }
    }

    fn record(
        self,
        asked_model: String,
        response: &StepResponse,
    ) -> impl Future<Output = laravel::Result<()>> + Send + use<> {
        let (usage, model) = (response.usage.clone(), response.model.clone());
        let provider = match self.connection {
            Some((_, provider)) => Some(provider),
            None => chosen_model::server_provider(&response.provider),
        };
        let cost = prices::told(provider, &response.raw_usage);

        async move {
            if let (Some((id, _)), Some(version)) = (self.connection, &self.key_version) {
                Box::pin(expiries::worked(id, version)).await;
            }

            // Some providers don't count, or not when an answer breaks off...
            if usage.total_tokens() == 0 {
                return Ok(());
            }

            create!(UsageRecord {
                user_id: self.person.id(),
                nano_id: self.nano_id,
                nano_name: self.nano_name,
                connection_id: self.connection.map(|(id, _)| id),
                provider: provider,
                model: model,
                asked_model: asked_model,
                purpose: self.purpose,
                input_tokens: usage.input_tokens,
                cached_tokens: usage.cache_read_input_tokens.unwrap_or_default(),
                cache_write_tokens: usage.cache_write_input_tokens.unwrap_or_default(),
                output_tokens: usage.output_tokens,
                seconds: None::<u32>,
                characters: None::<u32>,
                cost: cost,
                price_after: (cost.is_none() && prices::may_know(provider)).then(|| Timestamp::from(laravel::now())),
            })
            .await?;

            laravel::resolve::<Feed>().await?.person_changed(self.person);

            Ok(())
        }
    }
}

/// Save a record without holding up the answer.
fn write_down(record: impl Future<Output = laravel::Result<()>> + Send + 'static) {
    let saving = task::spawn(async move {
        if let Err(error) = record.await {
            laravel::report(error);
        }
    });

    SAVING.lock().unwrap_or_else(PoisonError::into_inner).push(saving);
}

/// Wait until every answer so far is written down. The runner does after each run, because a server
/// that's shutting down only waits for the runner.
pub async fn settle() {
    // Or the second of two that wait would find nothing left, and go on before it's saved...
    static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _turn = ONE_AT_A_TIME.lock().await;
    let saving = std::mem::take(&mut *SAVING.lock().unwrap_or_else(PoisonError::into_inner));

    for record in saving {
        // One that panicked has already been reported...
        let _ = record.await;
    }
}

/// Work out the cost of new answers. The price they get stays with them.
///
/// A model can be newer than the list, so one without a price is tried again for a while.
pub async fn price_new() -> laravel::Result<()> {
    let records = UsageRecord::query()
        .filter(UsageRecord::price_after.le(laravel::now()))
        .order_by(UsageRecord::price_after.asc())
        .limit(BATCH)
        .get()
        .await?;

    if records.is_empty() {
        return Ok(());
    }

    match prices::load().await? {
        Some(prices) => price(records, &prices).await,
        None => Ok(()),
    }
}

/// The same for one person, right before their next answer. It never waits for the list.
pub async fn price_known(person: Person) -> laravel::Result<()> {
    let records = UsageRecord::query()
        .filter(UsageRecord::user_id.eq(person.id()))
        .filter(UsageRecord::price_after.le(laravel::now()))
        .limit(BATCH)
        .get()
        .await?;

    if records.is_empty() {
        return Ok(());
    }

    match prices::saved().await? {
        Some(prices) => price(records, &prices).await,
        None => Ok(()),
    }
}

async fn price(records: Vec<UsageRecord>, prices: &Prices) -> laravel::Result<()> {
    let now = laravel::now();
    let gave_up = Timestamp::from(&now - KEEP_TRYING_DAYS.days());
    let next_list = Timestamp::from(&now + 1.day());
    let mut priced = BTreeMap::new();

    for record in records {
        let cost = prices.cost(&record);
        let try_again = cost.is_none() && record.created_at > gave_up;

        UsageRecord::query()
            .filter(UsageRecord::id.eq(record.id))
            .update()
            .cost(cost)
            .price_after(try_again.then_some(next_list))
            .await?;

        if cost.is_some() {
            priced.insert(record.user_id, Person::from(&record));
        }
    }

    let feed = laravel::resolve::<Feed>().await?;

    for person in priced.into_values() {
        feed.person_changed(person);
    }

    Ok(())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, serde::Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Range {
    Week,
    /// The last 30 days.
    Month,
    /// Since the first, like a spending limit.
    #[default]
    ThisMonth,
    All,
}

impl Range {
    /// Days start at midnight UTC, like the ones providers count.
    fn first_day(self) -> Option<Date> {
        let today = today();

        match self {
            Self::Week => Some(today - 6.days()),
            Self::Month => Some(today - 29.days()),
            Self::ThisMonth => Some(today.first_of_month()),
            Self::All => None,
        }
    }
}

/// What to call something that asked a model for no nano in particular.
fn without_a_nano(purpose: Purpose) -> &'static str {
    match purpose {
        Purpose::Speak => "Reading aloud",
        Purpose::Test => "Trying out a model",
        _ => "Dictation",
    }
}

fn today() -> Date {
    Offset::UTC.to_datetime(laravel::now().timestamp()).date()
}

/// What someone wants to see.
#[derive(Default)]
pub struct Selection {
    pub range: Range,
    pub nano_id: Option<u64>,
    /// A [`ModelUsage::key`].
    pub model: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Figures {
    pub calls: i64,
    pub input_tokens: i64,
    pub cached_tokens: i64,
    pub output_tokens: i64,
    /// What providers charge for it, as far as it's known.
    pub cost: f64,
    /// What the part on a ChatGPT plan would have cost with a key.
    pub plan_value: f64,
    /// How many of the calls that aren't on a plan have no known cost.
    pub unpriced: i64,
    /// How much was said, in seconds.
    pub seconds: i64,
    /// How much was read aloud.
    pub characters: i64,
}

#[derive(Serialize)]
pub struct DayUsage {
    pub date: Date,
    #[serde(flatten)]
    pub figures: Figures,
}

#[derive(Serialize)]
pub struct ModelUsage {
    pub key: String,
    pub model: String,
    pub provider: &'static str,
    pub on_plan: bool,
    #[serde(flatten)]
    pub figures: Figures,
}

#[derive(Serialize)]
pub struct NanoUsage {
    /// Empty for dictating and reading aloud, which are for no nano in particular.
    pub id: Option<u64>,
    pub name: String,
    /// The one it used most first.
    pub models: Vec<String>,
    #[serde(flatten)]
    pub figures: Figures,
}

#[derive(Serialize)]
pub struct Choice {
    pub value: String,
    pub label: String,
}

#[derive(Serialize)]
pub struct Report {
    pub range: Range,
    pub nano: Option<u64>,
    pub model: Option<String>,
    /// The first day it covers, or nothing for everything.
    pub from: Option<Date>,
    pub to: Date,
    pub totals: Figures,
    /// Only the days with something on them.
    pub days: Vec<DayUsage>,
    pub models: Vec<ModelUsage>,
    pub nanos: Vec<NanoUsage>,
    pub nano_choices: Vec<Choice>,
    pub model_choices: Vec<Choice>,
}

/// One day of one nano on one model.
#[derive(FromRow)]
struct Row {
    day: Date,
    nano_id: Option<u64>,
    nano_name: String,
    purpose: Purpose,
    provider: Option<Provider>,
    model: String,
    calls: i64,
    input_tokens: i64,
    cached_tokens: i64,
    output_tokens: i64,
    seconds: Option<i64>,
    characters: Option<i64>,
    cost: Option<f64>,
    with_cost: i64,
}

impl Row {
    fn on_plan(&self) -> bool {
        self.provider == Some(Provider::ChatGpt)
    }

    fn model_key(&self) -> String {
        format!("{}:{}", self.provider_label(), self.model)
    }

    fn provider_label(&self) -> &'static str {
        self.provider.map_or("Server", Provider::label)
    }
}

impl Figures {
    fn add(&mut self, row: &Row) {
        let cost = row.cost.unwrap_or_default();

        self.calls += row.calls;
        self.input_tokens += row.input_tokens;
        self.cached_tokens += row.cached_tokens;
        self.output_tokens += row.output_tokens;
        self.seconds += row.seconds.unwrap_or_default();
        self.characters += row.characters.unwrap_or_default();

        if row.on_plan() {
            self.plan_value += cost;
        } else {
            self.cost += cost;
            self.unpriced += row.calls - row.with_cost;
        }
    }

    /// Most first: by what it cost, and by tokens and calls where that isn't known.
    fn compare(&self, other: &Self) -> Ordering {
        let size = |figures: &Self| (figures.input_tokens + figures.output_tokens, figures.calls);

        other
            .cost
            .total_cmp(&self.cost)
            .then_with(|| size(other).cmp(&size(self)))
    }
}

pub async fn report(user: &User, selection: Selection) -> laravel::Result<Report> {
    let from = selection.range.first_day();
    let rows = rows(user.id, None, from).await?;
    // A renamed nano goes by its latest name...
    let names: BTreeMap<u64, String> = spaces::nanos_of(user)
        .await?
        .into_iter()
        .map(|nano| (nano.id, nano.name))
        .collect();
    // One in a space they left is still there, but its name now is none of their business...
    let there: BTreeSet<u64> = Nano::query()
        .filter(Nano::id.is_in(rows.iter().filter_map(|row| row.nano_id).collect::<BTreeSet<_>>()))
        .get()
        .await?
        .into_iter()
        .map(|nano| nano.id)
        .collect();
    let name = |row: &Row| {
        let Some(id) = row.nano_id else {
            return without_a_nano(row.purpose).to_owned();
        };

        match names.get(&id) {
            Some(name) => name.clone(),
            None if there.contains(&id) => row.nano_name.clone(),
            None => format!("{} (deleted)", row.nano_name),
        }
    };

    let mut nano_choices = BTreeMap::new();
    let mut model_choices = BTreeMap::new();
    let mut totals = Figures::default();
    let mut days: BTreeMap<Date, Figures> = BTreeMap::new();
    let mut models: BTreeMap<String, ModelUsage> = BTreeMap::new();
    let mut nanos: BTreeMap<(Option<u64>, Option<&str>), NanoUsage> = BTreeMap::new();
    // What each of them used of each model...
    let mut shares: BTreeMap<_, BTreeMap<String, Figures>> = BTreeMap::new();

    for row in &rows {
        let key = row.model_key();

        if let Some(id) = row.nano_id {
            nano_choices.insert(id, name(row));
        }

        model_choices.insert(key.clone(), format!("{} ({})", row.model, row.provider_label()));

        let wanted = selection.nano_id.is_none_or(|id| Some(id) == row.nano_id)
            && selection.model.as_ref().is_none_or(|model| *model == key);

        if !wanted {
            continue;
        }

        totals.add(row);
        days.entry(row.day).or_default().add(row);
        models
            .entry(key.clone())
            .or_insert_with(|| ModelUsage {
                key,
                model: row.model.clone(),
                provider: row.provider_label(),
                on_plan: row.on_plan(),
                figures: Figures::default(),
            })
            .figures
            .add(row);
        let what = row.nano_id.is_none().then(|| without_a_nano(row.purpose));
        let user = (row.nano_id, what);
        nanos
            .entry(user)
            .or_insert_with(|| NanoUsage {
                id: row.nano_id,
                name: name(row),
                models: Vec::new(),
                figures: Figures::default(),
            })
            .figures
            .add(row);
        shares
            .entry(user)
            .or_default()
            .entry(row.model.clone())
            .or_default()
            .add(row);
    }

    let mut models: Vec<_> = models.into_values().collect();
    for (user, share) in shares {
        let mut share: Vec<_> = share.into_iter().collect();
        share.sort_by(|(_, one), (_, other)| one.compare(other));

        if let Some(nano) = nanos.get_mut(&user) {
            nano.models = share.into_iter().map(|(model, _)| model).collect();
        }
    }

    let mut nanos: Vec<_> = nanos.into_values().collect();
    models.sort_by(|one, other| one.figures.compare(&other.figures));
    nanos.sort_by(|one, other| one.figures.compare(&other.figures));

    Ok(Report {
        range: selection.range,
        nano: selection.nano_id,
        model: selection.model,
        from,
        to: today(),
        totals,
        days: days
            .into_iter()
            .map(|(date, figures)| DayUsage { date, figures })
            .collect(),
        models,
        nanos,
        nano_choices: choices(nano_choices),
        model_choices: choices(model_choices),
    })
}

/// What one nano used for this person in the last 30 days.
pub async fn of_nano(nano: &Nano, person: impl Into<Person>) -> laravel::Result<Figures> {
    let mut figures = Figures::default();

    for row in rows(person.into().id(), Some(nano.id), Range::Month.first_day()).await? {
        figures.add(&row);
    }

    Ok(figures)
}

fn choices<K: ToString>(from: BTreeMap<K, String>) -> Vec<Choice> {
    from.into_iter()
        .map(|(value, label)| Choice {
            value: value.to_string(),
            label,
        })
        .collect()
}

async fn rows(user_id: u64, nano_id: Option<u64>, from: Option<Date>) -> laravel::Result<Vec<Row>> {
    let mut query = db::table("usage_records").filter(col("user_id").eq(user_id));

    if let Some(nano_id) = nano_id {
        query = query.filter(col("nano_id").eq(nano_id));
    }

    if let Some(from) = from {
        let start = Offset::UTC.to_timestamp(from.at(0, 0, 0, 0))?;
        query = query.filter(col("created_at").ge(start));
    }

    query
        .select((
            col("created_at").date().alias("day"),
            "nano_id",
            col("nano_name").max().alias("nano_name"),
            "purpose",
            "provider",
            "model",
            col("*").count().alias("calls"),
            col("input_tokens").sum().alias("input_tokens"),
            col("cached_tokens").sum().alias("cached_tokens"),
            col("output_tokens").sum().alias("output_tokens"),
            col("seconds").sum().alias("seconds"),
            col("cost").sum().alias("cost"),
        ))
        .add_select((
            col("cost").count().alias("with_cost"),
            col("characters").sum().alias("characters"),
        ))
        .group_by([
            col("created_at").date(),
            col("nano_id"),
            col("purpose"),
            col("provider"),
            col("model"),
        ])
        .get()
        .await
}

/// What nanos used of someone's ChatGPT plan. OpenAI doesn't tell other apps what's left of it.
#[derive(Serialize)]
pub struct PlanUsage {
    pub id: u64,
    pub account: Option<String>,
    pub five_hours: i64,
    pub week: i64,
    pub month: i64,
}

pub async fn plans(user_id: u64) -> laravel::Result<Vec<PlanUsage>> {
    let mut plans = Vec::new();

    for connection in connected(user_id, Provider::ChatGpt).await? {
        plans.push(PlanUsage {
            id: connection.id,
            five_hours: tokens_since(connection.id, 5).await?,
            week: tokens_since(connection.id, 7 * 24).await?,
            month: tokens_since(connection.id, 30 * 24).await?,
            account: connection.key_hint,
        });
    }

    Ok(plans)
}

async fn tokens_since(connection_id: u64, hours: i64) -> laravel::Result<i64> {
    let since = Timestamp::from(laravel::now() - hours.hours());
    let (input, output): (Option<i64>, Option<i64>) = db::table("usage_records")
        .filter(col("connection_id").eq(connection_id))
        .filter(col("created_at").ge(since))
        .select((col("input_tokens").sum(), col("output_tokens").sum()))
        .first_or_fail()
        .await?;

    Ok(input.unwrap_or_default() + output.unwrap_or_default())
}

/// An OpenRouter key, whose limits the provider tells.
#[derive(Serialize)]
pub struct LimitedKey {
    pub id: u64,
    pub key_hint: Option<String>,
}

pub async fn limited_keys(user_id: u64) -> laravel::Result<Vec<LimitedKey>> {
    Ok(connected(user_id, Provider::OpenRouter)
        .await?
        .into_iter()
        .map(|ModelConnection { id, key_hint, .. }| LimitedKey { id, key_hint })
        .collect())
}

/// Ask OpenRouter what's left on each key, by its connection. The other providers don't tell a
/// normal key.
pub async fn allowances(user_id: u64) -> laravel::Result<BTreeMap<u64, Option<Allowance>>> {
    let mut allowances = BTreeMap::new();

    for connection in connected(user_id, Provider::OpenRouter).await? {
        let allowance = match chosen_model::access(&connection).await? {
            Ok(access) => access.allowance().await,
            Err(_) => None,
        };

        allowances.insert(connection.id, allowance);
    }

    Ok(allowances)
}

async fn connected(user_id: u64, provider: Provider) -> laravel::Result<Vec<ModelConnection>> {
    ModelConnection::query()
        .filter(ModelConnection::user_id.eq(user_id))
        .filter(ModelConnection::provider.eq(provider))
        .order_by(ModelConnection::id.asc())
        .get()
        .await
}
