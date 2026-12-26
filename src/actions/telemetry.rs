//! The usage report: once a day, how much this install was used and with which models.
//!
//! It has nobody's name, words, addresses or files in it, and `docs/telemetry.md` lists every field. Whoever runs the
//! install is told first, sees the exact report in Settings, and turns it off with `TELEMETRY=off`. Whatever is added
//! here goes into that guide and into `telemetry/src/report.ts`, which refuses what it doesn't know.

use std::collections::BTreeMap;

use laravel::db::{self, FromRow, col};
use laravel::http::client;
use laravel::model::{create, update};
use laravel::time::civil::Date;
use laravel::time::tz::Offset;
use laravel::time::{Timestamp, ToSpan};
use serde::Serialize;

use crate::actions::places;
use crate::config::services::{ModelList, Telemetry};
use crate::models::{ChatApp, Mailbox, McpServer, Nano, Place, Provider, Run, SignIn, TelegramBot, UsageReport, User};
use crate::services::apps;
use crate::services::error_reports::{ErrorReports, Kind};
use crate::services::prices::{self, Prices};

/// What a model or an app is called that isn't on a public list, because its name can be someone's own.
const OTHER: &str = "other";
const MAX_MODELS: usize = 100;
const MAX_ERRORS: usize = 50;
const MAX_NAME: usize = 120;
/// The server refuses more, and an error that's refused would be counted again the next day.
const MAX_TIMES: u64 = 1_000_000;

/// All that ever goes out.
#[derive(Debug, Serialize)]
pub struct Report {
    /// The random number of this install.
    install: String,
    /// The day it's about, in UTC.
    day: Date,
    version: &'static str,
    /// Where nanos' computers run.
    computers: Place,
    people: &'static str,
    nanos: &'static str,
    /// Pieces of work on that day.
    runs: &'static str,
    apps: Vec<AppUse>,
    /// Where people reach their nanos outside of Nanocrew.
    channels: Vec<String>,
    models: Vec<ModelUse>,
    errors: Vec<ErrorCount>,
}

#[derive(Debug, Serialize)]
struct AppUse {
    /// Its ID in our own list.
    app: &'static str,
    /// How often it's connected, because each person connects their own.
    connections: &'static str,
}

#[derive(Debug, Serialize)]
struct ModelUse {
    provider: Option<Provider>,
    model: String,
    requests: u64,
    input_tokens: u64,
    output_tokens: u64,
}

#[derive(Debug, Serialize)]
struct ErrorCount {
    #[serde(rename = "type")]
    name: String,
    /// The file and line of our code.
    place: String,
    times: u64,
}

/// Why no report goes out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Off {
    /// `TELEMETRY` says so.
    Setting,
    /// `DO_NOT_TRACK` does.
    DoNotTrack,
    /// Someone works on Nanocrew here.
    Development,
}

pub fn off() -> Option<Off> {
    let config = laravel::config();
    let telemetry = config.section::<Telemetry>();
    let wishes = telemetry.do_not_track.as_deref().map(str::trim).unwrap_or_default();

    if !telemetry.consent.0 {
        Some(Off::Setting)
    } else if !matches!(wishes.to_ascii_lowercase().as_str(), "" | "0" | "false") {
        Some(Off::DoNotTrack)
    } else if config.app.env.is_local() {
        Some(Off::Development)
    } else {
        None
    }
}

pub async fn current() -> laravel::Result<Option<UsageReport>> {
    UsageReport::query().order_by(UsageReport::id.asc()).first().await
}

/// What whoever runs the install still has to be shown.
#[derive(Serialize)]
pub struct Notice {
    /// Whether it was on their screen before.
    was_shown: bool,
}

/// The notice about reports, until it's put away.
pub async fn notice() -> laravel::Result<Option<Notice>> {
    if off().is_some() {
        return Ok(None);
    }

    let report = current().await?;
    let is_done = report.as_ref().is_some_and(|report| report.dismissed_at.is_some());

    Ok((!is_done).then_some(Notice {
        was_shown: report.is_some(),
    }))
}

/// The notice is on their screen. From then on they have a day to turn reports off.
pub async fn tell() -> laravel::Result<()> {
    if off().is_some() {
        return Ok(());
    }

    db::transaction(async |_| {
        if current().await?.is_none() {
            create!(UsageReport {
                install: laravel::str::uuid().to_string(),
                told_at: laravel::now(),
            })
            .await?;
        }

        Ok(())
    })
    .await
}

pub async fn dismiss() -> laravel::Result<()> {
    tell().await?;

    if let Some(mut report) = current().await?
        && report.dismissed_at.is_none()
    {
        update!(report {
            dismissed_at: Some(Timestamp::from(laravel::now()))
        })
        .await?;
    }

    Ok(())
}

/// Report yesterday, unless that's done. If it doesn't get through all day, nobody hears of that day.
pub async fn report_due() -> laravel::Result<()> {
    if off().is_some() {
        return Ok(());
    }

    let Some(mut state) = current().await? else {
        return Ok(());
    };
    let day = today() - 1.day();

    // Nobody hears of the day they were told on either, so there's always a whole one before the first report...
    if day <= day_of(state.told_at) || state.reported_day.is_some_and(|reported| reported >= day) {
        return Ok(());
    }

    let Some(names) = names().await? else {
        return Ok(());
    };
    let errors = laravel::resolve::<ErrorReports>().await?;
    let counts = errors.take_counts();
    let sent = match build(&state.install, day, &names, counts.clone()).await {
        Ok(report) => send(&report).await,
        Err(error) => {
            errors.put_back(counts);
            return Err(error);
        }
    };

    if let Err(reason) = sent {
        errors.put_back(counts);
        tracing::info!(reason, "the usage report didn't get through");
        return Ok(());
    }

    update!(state {
        reported_day: Some(day)
    })
    .await?;

    Ok(())
}

/// What today's report would be if the day ended now, for whoever runs the install.
pub async fn preview() -> laravel::Result<Report> {
    let state = current().await?;
    let install = state.map_or_else(|| "not made yet".to_owned(), |state| state.install);
    let names = Names(prices::saved().await?);
    let errors = laravel::resolve::<ErrorReports>().await?.counts();

    build(&install, today(), &names, errors).await
}

async fn send(report: &Report) -> Result<(), String> {
    let response = client::post(&laravel::config().section::<Telemetry>().url)
        .json(report)
        .total_timeout(30.seconds())
        .await
        .map_err(|_| "it couldn't be reached".to_owned())?;

    match response.successful() {
        true => Ok(()),
        false => Err(format!("it answered {}", response.status())),
    }
}

/// The public list of models. Without it, every one is `other`.
struct Names(Option<Prices>);

/// Nothing while the list can't be reached, because an hour later the names may be there.
async fn names() -> laravel::Result<Option<Names>> {
    let prices = prices::load().await?;
    let is_off = laravel::config().section::<ModelList>().url == "off";

    Ok((prices.is_some() || is_off).then_some(Names(prices)))
}

impl Names {
    fn of(&self, used: &Used) -> String {
        let listed = self.0.as_ref().zip(used.provider).and_then(|(prices, provider)| {
            prices
                .listed(provider, &used.asked_model)
                .or_else(|| prices.listed(provider, &used.model))
        });

        listed.unwrap_or(OTHER).to_owned()
    }
}

#[derive(FromRow)]
struct Used {
    provider: Option<Provider>,
    model: String,
    asked_model: String,
    requests: i64,
    input_tokens: i64,
    output_tokens: i64,
}

async fn build(install: &str, day: Date, names: &Names, errors: Vec<(Kind, u64)>) -> laravel::Result<Report> {
    let (from, to) = (start_of(day)?, start_of(day + 1.day())?);
    let used: Vec<Used> = db::table("usage_records")
        .filter(col("created_at").ge(from))
        .filter(col("created_at").lt(to))
        .select((
            "provider",
            "model",
            "asked_model",
            col("*").count().alias("requests"),
            col("input_tokens").sum().alias("input_tokens"),
            col("output_tokens").sum().alias("output_tokens"),
        ))
        .group_by([col("provider"), col("model"), col("asked_model")])
        .get()
        .await?;
    let mut models = BTreeMap::new();

    for used in used {
        let key = (used.provider.map(Provider::label), names.of(&used));
        let model = models.entry(key).or_insert_with_key(|(_, name)| ModelUse {
            provider: used.provider,
            model: name.clone(),
            requests: 0,
            input_tokens: 0,
            output_tokens: 0,
        });

        model.requests += used.requests.unsigned_abs();
        model.input_tokens += used.input_tokens.unsigned_abs();
        model.output_tokens += used.output_tokens.unsigned_abs();
    }

    let mut models: Vec<_> = models.into_values().collect();
    models.sort_by_key(|model| std::cmp::Reverse(model.requests));
    models.truncate(MAX_MODELS);

    let mut errors: Vec<_> = errors
        .into_iter()
        .map(|(kind, times)| ErrorCount {
            name: kind.name.chars().take(MAX_NAME).collect(),
            place: kind.place.chars().take(MAX_NAME).collect(),
            times: times.min(MAX_TIMES),
        })
        .collect();
    errors.sort_by(|one, other| {
        other
            .times
            .cmp(&one.times)
            .then_with(|| (&one.place, &one.name).cmp(&(&other.place, &other.name)))
    });
    errors.truncate(MAX_ERRORS);

    Ok(Report {
        install: install.to_owned(),
        day,
        version: env!("CARGO_PKG_VERSION"),
        computers: places::current().await?,
        people: about(User::query().count().await?),
        nanos: about(Nano::query().filter(Nano::archived_at.is_null()).count().await?),
        runs: about(
            Run::query()
                .filter(Run::created_at.ge(from))
                .filter(Run::created_at.lt(to))
                .count()
                .await?,
        ),
        apps: apps().await?,
        channels: channels().await?,
        models,
        errors,
    })
}

/// The apps people connected, without what someone called theirs or where it is.
async fn apps() -> laravel::Result<Vec<AppUse>> {
    let connected = McpServer::query()
        .filter(McpServer::needs_sign_in.eq(false))
        .get()
        .await?;
    let mut apps = BTreeMap::new();

    for server in connected {
        let app = match apps::at(&server.address) {
            Some(app) => app.id,
            None if server.sign_in == SignIn::Managed => "composio",
            None => OTHER,
        };

        *apps.entry(app).or_insert(0) += 1;
    }

    Ok(apps
        .into_iter()
        .map(|(app, count)| AppUse {
            app,
            connections: about(count),
        })
        .collect())
}

async fn channels() -> laravel::Result<Vec<String>> {
    let mut channels = Vec::new();

    if TelegramBot::query().exists().await? {
        channels.push("telegram".to_owned());
    }
    if Mailbox::query().exists().await? {
        channels.push("mail".to_owned());
    }
    for app in ChatApp::query().get().await? {
        channels.push(app.kind.name().to_lowercase());
    }

    channels.sort();

    Ok(channels)
}

/// Roughly how many, so that nobody can tell an install by its numbers.
fn about(count: u64) -> &'static str {
    match count {
        0 => "0",
        1 => "1",
        2..=5 => "2-5",
        6..=20 => "6-20",
        21..=100 => "21-100",
        101..=500 => "101-500",
        _ => "501+",
    }
}

fn today() -> Date {
    day_of(Timestamp::from(laravel::now()))
}

fn day_of(time: Timestamp) -> Date {
    Offset::UTC.to_datetime(time).date()
}

fn start_of(day: Date) -> laravel::Result<Timestamp> {
    Ok(Offset::UTC.to_timestamp(day.at(0, 0, 0, 0))?)
}
