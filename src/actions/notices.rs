use laravel::time::SignedDuration;

use crate::actions::telegram::{self, cards, replies};
use crate::actions::{nano_choices, previews, push};
use crate::models::{Nano, Notify, Routine, Run, RunStatus, TelegramAccount, Trigger, User};
use crate::services::telegram::format::Rich;
use crate::services::watchers::Watchers;

/// From how long on work counts as a long task, waiting included.
const LONG: SignedDuration = SignedDuration::from_mins(1);

const PREVIEW_CHARS: usize = 280;

/// A run waits for its owner. Call it in the transaction that makes it wait.
pub async fn asked(run_id: u64, nano: &Nano) -> laravel::Result<()> {
    let run = Run::find_or_fail(run_id).await?;
    let account = reachable(&run).await?;

    // Whoever wrote in Telegram gets the question there, wherever else they're looking...
    if let Some(account) = &account
        && replies::said_so_far(&run, nano, account).await?
    {
        return cards::ask(account, &run, nano, false).await;
    }

    if notify(&run, nano).await? == Notify::Nothing || is_open(&run, nano).await? {
        return Ok(());
    }

    let is_private = User::find_or_fail(run.user_id).await?.private_notifications;

    if let Some(account) = account.filter(|account| account.notices) {
        cards::ask(&account, &run, nano, is_private).await?;
    }

    let body = if is_private {
        "A nano needs your answer.".to_owned()
    } else {
        let asked = cards::questions(&run, nano).await?;

        shorten(&asked.iter().map(cards::name).collect::<Vec<_>>().join(", "))
    };

    push::queue(
        &run,
        nano,
        &push::Notice {
            title: title(nano, "needs your answer", is_private),
            body,
            tag: "asked",
        },
    )
    .await
}

/// A run is over. Call it last in the transaction that ends it, because by then it's clear which
/// messages it answered.
pub async fn ended(run: &Run, nano: &Nano, status: RunStatus, error: Option<&str>) -> laravel::Result<()> {
    let account = reachable(run).await?;

    if let Some(account) = &account
        && replies::answer(run, nano, account, status, error).await?
    {
        return Ok(());
    }

    if status == RunStatus::Stopped {
        return Ok(());
    }

    let (error, note) = if status == RunStatus::Completed {
        (None, error)
    } else {
        (error, None)
    };
    let came_to = match error {
        Some(error) => error.to_owned(),
        None => replies::said(nano, run.id, 0)
            .await?
            .pop()
            .map(|said| said.content)
            .unwrap_or_default(),
    };
    let reached_limit = run.reached_limit && error.is_none();
    let sent_on = match &account {
        Some(account) => {
            reports_to_telegram(run).await? && !came_to.is_empty() && {
                let mut text = Rich::default();
                text.push_bold(&format!(
                    "{}: {}{}",
                    nano.name,
                    run.routine_name.as_deref().unwrap_or("Routine"),
                    if reached_limit { " (reached its limit)" } else { "" }
                ));
                text.push("\n");
                text.append(Rich::markdown(&came_to));
                if let Some(note) = note {
                    text.push(&format!("\n\n{note}"));
                }
                replies::send(account, nano, &text).await?;
                replies::send_pages(account, nano, run.id, 0).await?;

                true
            }
        }
        None => false,
    };

    let is_routine = run.trigger == Trigger::Routine;
    let is_long = laravel::now().timestamp().duration_since(run.created_at) >= LONG;

    if !(is_routine || is_long) || notify(run, nano).await? != Notify::Everything || is_open(run, nano).await? {
        return Ok(());
    }

    let is_private = User::find_or_fail(run.user_id).await?.private_notifications;
    let what = match (is_routine, error) {
        (true, None) if reached_limit => "A routine reached its limit, so it may not be done.",
        (false, None) if reached_limit => "A nano reached its limit, so it may not be done.",
        (true, None) => "A routine has something for you.",
        (true, Some(_)) => "A routine failed.",
        (false, None) => "A nano is done.",
        (false, Some(_)) => "A nano couldn’t finish.",
    };
    let ended = match (&run.routine_name, error) {
        (Some(name), None) if reached_limit => format!("{name} (reached its limit)"),
        (Some(name), _) => name.clone(),
        (None, None) if reached_limit => "reached its limit".to_owned(),
        (None, None) => "done".to_owned(),
        (None, Some(_)) => "couldn’t finish".to_owned(),
    };
    let preview = shorten(&previews::plain(&came_to));

    if let Some(account) = account.filter(|account| account.notices && !sent_on) {
        let mut text = Rich::default();

        if is_private {
            text.push(what);
        } else {
            text.push_bold(&title(nano, &ended, false));
            text.push(&format!("\n{preview}"));
        }

        text.push(&format!("\n{}", telegram::chat_address(nano)));
        replies::send(&account, nano, &text).await?;
    }

    push::queue(
        run,
        nano,
        &push::Notice {
            title: title(nano, &ended, is_private),
            body: if is_private || preview.is_empty() {
                what.to_owned()
            } else {
                preview
            },
            tag: "done",
        },
    )
    .await
}

/// Their Telegram account, unless they blocked the bot.
async fn reachable(run: &Run) -> laravel::Result<Option<TelegramAccount>> {
    let account = telegram::accounts::of(run.user_id).await?;

    Ok(account.filter(|account| !account.blocked))
}

fn title(nano: &Nano, what: &str, is_private: bool) -> String {
    if is_private {
        laravel::config().app.name.clone()
    } else {
        format!("{}: {what}", nano.name)
    }
}

/// What the run's person wants to hear about this nano.
async fn notify(run: &Run, nano: &Nano) -> laravel::Result<Notify> {
    Ok(nano_choices::of(nano, run).await?.notify)
}

async fn is_open(run: &Run, nano: &Nano) -> laravel::Result<bool> {
    Ok(laravel::resolve::<Watchers>().await?.is_watched(run, nano))
}

async fn reports_to_telegram(run: &Run) -> laravel::Result<bool> {
    match run.routine_id {
        Some(id) => Ok(Routine::find(id).await?.is_some_and(|routine| routine.to_telegram)),
        None => Ok(false),
    }
}

fn shorten(text: &str) -> String {
    let mut short: String = text.chars().take(PREVIEW_CHARS).collect();

    if short.len() < text.len() {
        short.push('…');
    }

    crate::services::hidden::reveal(&short)
}
