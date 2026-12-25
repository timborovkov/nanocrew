//! What people let their nanos spend in a month, and the switch that pauses all of their nanos.
//!
//! Both are one person's, like what their nanos cost. Every answer from a model asks `before_asking`, so no
//! work gets around them, whichever nano does it.

use std::borrow::Cow;

use laravel::db;
use laravel::model::{create, update};
use laravel::time::Timestamp;
use laravel::time::tz::Offset;
use serde::Serialize;

use crate::actions::devices::Login;
use crate::actions::{delegation, goals, meetings, notices, phone_calls, spaces, usage};
use crate::ai::chosen_model;
use crate::models::{Nano, NanoChoice, Notify, Person, Provider, User};
use crate::services::feed::Feed;
use crate::services::prices;

/// Why someone's nanos don't work right now.
#[derive(Clone, Debug, PartialEq)]
pub enum Hold {
    /// They paused all of them.
    Paused,
    /// They reached their limit for this month.
    Spent(f64),
    /// They reached the one they set for this nano.
    SpentByNano(f64),
}

impl Hold {
    /// What to tell them, and how to go on.
    pub fn reason(&self) -> Cow<'static, str> {
        match self {
            Self::Paused => "You paused all your nanos. Let them go on in Settings, under Usage.".into(),
            Self::Spent(limit) => format!(
                "You reached your spending limit of ${limit:.2} for this month. Raise it in Settings, under Usage, or \
                 wait for the next month."
            )
            .into(),
            Self::SpentByNano(limit) => format!(
                "This nano reached the limit of ${limit:.2} you gave it for this month. Raise it in its profile, or \
                 wait for the next month."
            )
            .into(),
        }
    }
}

/// Whether something keeps this person's nanos from working. `is_paid` says if they pay for each answer:
/// a limit is no reason to hold back a model that costs nothing more.
pub async fn hold(person: Person, nano_id: Option<u64>, is_paid: bool) -> laravel::Result<Option<Hold>> {
    let user = User::find_or_fail(person.id()).await?;

    if user.nanos_paused_at.is_some() {
        return Ok(Some(Hold::Paused));
    }

    if !is_paid {
        return Ok(None);
    }

    if let Some(limit) = user.spending_limit
        && spent(person, None).await? >= limit
    {
        return Ok(Some(Hold::Spent(limit)));
    }

    if let Some(nano_id) = nano_id
        && let Some(limit) = nano_limit(person, nano_id).await?
        && spent(person, Some(nano_id)).await? >= limit
    {
        return Ok(Some(Hold::SpentByNano(limit)));
    }

    Ok(None)
}

/// The same for a nano that's about to start on something by itself.
pub async fn hold_on(nano: &Nano, person: impl Into<Person>) -> laravel::Result<Option<Hold>> {
    let person = person.into();
    let is_paid = prices::is_paid(chosen_model::provider_for(nano, person).await?);

    hold(person, Some(nano.id), is_paid).await
}

/// The same right before a model is asked, with everything counted that it answered so far. What it's still
/// answering meanwhile isn't there yet, so someone can end up a little over their limit.
pub async fn before_asking(
    person: Person,
    nano_id: Option<u64>,
    provider: Option<Provider>,
) -> laravel::Result<Option<Hold>> {
    let is_paid = prices::is_paid(provider);

    if is_paid && has_limit(person, nano_id).await? {
        usage::settle().await;
        usage::price_known(person).await?;
    }

    hold(person, nano_id, is_paid).await
}

async fn has_limit(person: Person, nano_id: Option<u64>) -> laravel::Result<bool> {
    if User::find_or_fail(person.id()).await?.spending_limit.is_some() {
        return Ok(true);
    }

    Ok(match nano_id {
        Some(id) => nano_limit(person, id).await?.is_some(),
        None => false,
    })
}

async fn nano_limit(person: Person, nano_id: u64) -> laravel::Result<Option<f64>> {
    let choice = NanoChoice::query()
        .filter(NanoChoice::user_id.eq(person.id()))
        .filter(NanoChoice::nano_id.eq(nano_id))
        .first()
        .await?;

    Ok(choice.and_then(|choice| choice.spending_limit))
}

/// What someone spent this month, or on one nano, as far as it's known. A ChatGPT plan is paid already.
pub async fn spent(person: impl Into<Person>, nano_id: Option<u64>) -> laravel::Result<f64> {
    let (user_id, since) = (person.into().id(), month_start()?);
    let plan = Provider::ChatGpt;

    let spent: Option<f64> = db::query!(
        "SELECT CAST(TOTAL(cost) AS REAL) FROM usage_records
        WHERE user_id = {user_id} AND created_at >= {since} AND provider IS NOT {plan}
        AND ({nano_id} IS NULL OR nano_id = {nano_id})"
    )
    .scalar()
    .await?;

    Ok(spent.unwrap_or_default())
}

/// Months begin at midnight UTC, like the days on the page.
fn month_start() -> laravel::Result<Timestamp> {
    let today = Offset::UTC.to_datetime(laravel::now().timestamp()).date();

    Ok(Offset::UTC.to_timestamp(today.first_of_month().at(0, 0, 0, 0))?)
}

/// What the page about usage shows.
#[derive(Serialize)]
pub struct Card {
    limit: Option<f64>,
    spent: f64,
    paused: bool,
}

pub async fn card(user: &User) -> laravel::Result<Card> {
    Ok(Card {
        limit: user.spending_limit,
        spent: spent(user, None).await?,
        paused: user.nanos_paused_at.is_some(),
    })
}

/// What keeps all of someone's nanos from working, for every page to say.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OnHold {
    Paused,
    Spent,
}

pub async fn on_hold(user: &User) -> laravel::Result<Option<OnHold>> {
    Ok(match hold(user.into(), None, true).await? {
        Some(Hold::Paused) => Some(OnHold::Paused),
        Some(_) => Some(OnHold::Spent),
        None => None,
    })
}

/// Set how much someone's nanos may spend in a month, or take the limit away.
pub async fn limit(user: &User, login: &Login, limit: Option<f64>) -> laravel::Result<()> {
    login
        .transaction(async || {
            let mut user = User::find_or_fail(user.id).await?;

            // They hear about the new one again...
            update!(user {
                spending_limit: limit,
                limit_told_at: None::<Timestamp>,
            })
            .await
        })
        .await?;

    laravel::resolve::<Feed>().await?.person_changed(user);

    Ok(())
}

/// The same for what one nano does for them. Call it in `Login::transaction`.
pub async fn limit_nano(nano: &Nano, person: impl Into<Person>, limit: Option<f64>) -> laravel::Result<()> {
    let user_id = person.into().id();

    NanoChoice::update_or_create(
        NanoChoice::user_id.eq(user_id) & NanoChoice::nano_id.eq(nano.id),
        create!(NanoChoice {
            spending_limit: limit,
            limit_told_at: None::<Timestamp>,
            ..
        }),
    )
    .await?;

    Ok(())
}

/// End everything someone's nanos do for them, and let nothing new begin. It only ends something, so it
/// works in any login.
pub async fn pause(user: &User) -> laravel::Result<()> {
    let aftermath = db::transaction(async |_tx| {
        let mut user = User::find_or_fail(user.id).await?;
        let since = user.nanos_paused_at.unwrap_or_else(|| laravel::now().timestamp());
        update!(user {
            nanos_paused_at: Some(since)
        })
        .await?;

        // First, or the end of a run would have the nano go on with it...
        goals::stop_all((&user).into()).await?;

        delegation::end_all_for((&user).into()).await
    })
    .await?;

    laravel::resolve::<Feed>().await?.person_changed(user);

    aftermath.carry_out().await?;

    // Last, because they ask other servers...
    phone_calls::hang_up_all_for(user.into()).await?;
    meetings::leave_all_for(user.into()).await
}

/// Let someone's nanos work again. What they were doing stays ended.
pub async fn resume(user: &User, login: &Login) -> laravel::Result<()> {
    login
        .transaction(async || {
            let mut user = User::find_or_fail(user.id).await?;

            update!(user {
                nanos_paused_at: None::<Timestamp>
            })
            .await
        })
        .await?;

    laravel::resolve::<Feed>().await?.person_changed(user);

    Ok(())
}

/// Tell everyone who reached a limit, once for each month. Their routines stop without a word otherwise.
pub async fn tell_reached() -> laravel::Result<()> {
    let start = month_start()?;
    let is_new = |told: Option<Timestamp>| told.is_none_or(|told| told < start);
    let now = laravel::now().timestamp();

    let users = User::query().filter(User::spending_limit.is_not_null()).get().await?;

    for user in users.into_iter().filter(|user| is_new(user.limit_told_at)) {
        let Some(limit) = user.spending_limit else {
            continue;
        };

        if spent(&user, None).await? >= limit {
            db::transaction(async |_tx| {
                let mut user = User::find_or_fail(user.id).await?;

                // They may have changed it meanwhile, and then hear about the new one...
                if user.spending_limit != Some(limit) {
                    return Ok(());
                }

                update!(user {
                    limit_told_at: Some(now)
                })
                .await?;

                notices::limit_reached(&user, None, &Hold::Spent(limit)).await
            })
            .await?;
        }
    }

    let choices = NanoChoice::query()
        .filter(NanoChoice::spending_limit.is_not_null())
        .get()
        .await?;

    for choice in choices.into_iter().filter(|choice| is_new(choice.limit_told_at)) {
        let (Some(limit), Some(nano)) = (choice.spending_limit, Nano::find(choice.nano_id).await?) else {
            continue;
        };
        let user = User::find_or_fail(choice.user_id).await?;

        if spent(&user, Some(nano.id)).await? < limit || spaces::role(&user, nano.space_id).await?.is_none() {
            continue;
        }

        db::transaction(async |_tx| {
            let mut choice = NanoChoice::find_or_fail(choice.id).await?;

            if choice.spending_limit != Some(limit) {
                return Ok(());
            }

            update!(choice {
                limit_told_at: Some(now)
            })
            .await?;

            if choice.notify == Some(Notify::Nothing) {
                return Ok(());
            }

            notices::limit_reached(&user, Some(&nano), &Hold::SpentByNano(limit)).await
        })
        .await?;
    }

    Ok(())
}
