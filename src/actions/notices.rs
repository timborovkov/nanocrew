use std::collections::HashMap;

use laravel::time::{SignedDuration, Timestamp};

use crate::actions::backup_schedules::PAGE as BACKUPS;
use crate::actions::delegation::Errand;
use crate::actions::goals::News;
use crate::actions::messaging::{self, answers, asked};
use crate::actions::spending::Hold;
use crate::actions::telegram::{self, accounts, cards, replies};
use crate::actions::{chat_apps, mail, models, side_chats};
use crate::actions::{delegation, guest_chats, nano_choices, previews, push, questions, routine_runs, subagents};
use crate::models::{
    ChatId, GroupMessage, McpServer, ModelConnection, Nano, Notify, Person, Provider, Question, Room, Routine, Run,
    RunStatus, SignIn, TelegramAccount, Trigger, User,
};
use crate::services::telegram::format::Rich;
use crate::services::watchers::{Looking, Watchers};

/// From how long on work counts as a long task.
const LONG: SignedDuration = SignedDuration::from_mins(1);

const PREVIEW_CHARS: usize = 280;

/// How much of each option of a question fits in there. There are at most four.
const OPTION_CHARS: usize = 40;

const LIMITED: &str = "A nano got stuck, so it may not be done.";
const FAILED: &str = "A nano couldn’t finish.";

/// A run waits for its owner. Call it in the transaction that makes it wait.
pub async fn asked(run_id: u64, nano: &Nano) -> laravel::Result<()> {
    let run = Run::find_or_fail(run_id).await?;

    // Nobody waits for it, so the card in the chat has to do...
    if run.trigger.looks_back() {
        return Ok(());
    }

    // The card has what a guest wrote, which stays between the two of them, so a chat app only gets a link...
    if run.guest_id.is_some() {
        return guest_asks(&run, nano).await;
    }

    let account = reachable(&run).await?;

    // They're told in both, because a link to the app is all they get there...
    let told = chat_apps::replies::ask(&run, nano).await?;

    if ask_writers(&run, nano, account.as_ref()).await? {
        return Ok(());
    }

    if notify(&run, nano).await? == Notify::Nothing
        || is_open(&run, run.chat()).await?
        || is_open(&run, Looking::Approvals).await?
    {
        return Ok(());
    }

    let is_private = User::find_or_fail(run.user_id).await?.private_notifications;

    if let Some(account) = account.filter(|account| account.notices) {
        cards::ask(&account, &run, nano, is_private).await?;
    }

    let body = if is_private {
        "A nano needs your answer.".to_owned()
    } else {
        let asked = asked::questions(&run, nano).await?;
        let asked = asked.iter().map(asked::name).collect::<Vec<_>>().join(", ");

        shorten(&match Errand::of(&run).await? {
            Some(errand) => format!("{asked}, for {}", errand.from),
            None => asked,
        })
    };

    let title = title(&name_in(nano, run.room).await?, "needs your answer", is_private);
    let address = messaging::approval_address(&run);
    chat_apps::replies::notify((&run).into(), Some(nano), &title, &body, &address, &told, None).await?;

    push::queue_with_path(
        &run,
        nano,
        run.chat(),
        &messaging::approval_path(&run),
        &push::Notice {
            title,
            body,
            tag: "asked",
        },
    )
    .await
}

/// Tell whoever pays for a guest that what they wrote needs an answer, with a link to where that is.
async fn guest_asks(run: &Run, nano: &Nano) -> laravel::Result<()> {
    if notify(run, nano).await? == Notify::Nothing || is_open(run, Looking::Approvals).await? {
        return Ok(());
    }

    let is_private = User::find_or_fail(run.user_id).await?.private_notifications;
    let body = match guest_chats::visitor(run.guest_id).await? {
        Some(guest) if !is_private => shorten(&format!("For {}, a guest of “{}”", guest.name, guest.page)),
        _ => "A nano needs your answer.".to_owned(),
    };
    let title = title(&nano.name, "needs your answer", is_private);
    let address = messaging::approval_address(run);
    chat_apps::replies::notify(run.into(), Some(nano), &title, &body, &address, &[], None).await?;

    push::queue_with_path(
        run,
        nano,
        run.chat(),
        &messaging::approval_path(run),
        &push::Notice {
            title,
            body,
            tag: "asked",
        },
    )
    .await
}

/// Ask whoever wrote from outside the app right there, wherever else they're looking. Returns whether
/// anyone did. A mail only says where to answer, and may be read much later, so it doesn't count.
///
/// One run can answer messages from several channels, and each only knows its own. So all of them get
/// their turn before anything returns.
async fn ask_writers(run: &Run, nano: &Nano, account: Option<&TelegramAccount>) -> laravel::Result<bool> {
    let mut is_asked = false;

    if let Some(account) = account
        && replies::said_so_far(run, nano, account).await?
    {
        cards::ask(account, run, nano, false).await?;
        is_asked = true;
    }

    mail::replies::ask(run, nano).await?;

    Ok(is_asked)
}

/// Answer whoever wrote from outside the app, in every channel, as in `ask_writers`. Returns whether
/// anyone did.
async fn answer_writers(
    run: &Run,
    nano: &Nano,
    account: Option<&TelegramAccount>,
    status: RunStatus,
    error: Option<&str>,
) -> laravel::Result<bool> {
    let mut is_answered = false;

    if let Some(account) = account {
        is_answered |= replies::answer(run, nano, account, status, error).await?;
    }

    is_answered |= mail::replies::answer(run, nano, status, error).await?;
    is_answered |= chat_apps::replies::answer(run, nano, status, error).await?;

    Ok(is_answered)
}

/// A run is over. Call it last in the transaction that ends it, because by then it's clear which
/// messages it answered.
///
/// What one request led to is told once, when all of it is done, in the chat where it began. What a
/// nano did for another is part of that one's answer. `news` is about what it keeps at, if this was part of that.
pub async fn ended(
    run: &Run,
    nano: &Nano,
    status: RunStatus,
    error: Option<&str>,
    news: Option<News>,
) -> laravel::Result<()> {
    if run.trigger.looks_back() {
        return Ok(());
    }

    let account = reachable(run).await?;

    if answer_writers(run, nano, account.as_ref(), status, error).await? {
        return questions::was_told(run).await;
    }

    // How a subagent ends is for its nano, which tells what came of it...
    if run.subagent_id.is_some() {
        return Ok(());
    }

    if status == RunStatus::Stopped || delegation::is_awaited(run).await? {
        return Ok(());
    }

    if let Some(news) = news {
        return about_goal(run, nano, account, news).await;
    }

    // What another nano told it to do is work of its own, and began there...
    let told = match run.exchange_id {
        Some(_) if delegation::is_open(run).await? => return Ok(()),
        // One that was named in a group goes on with what began there...
        Some(id) => delegation::brought(id)
            .await?
            .filter(|told| told.trigger != Trigger::Mention),
        None => None,
    };

    if told.is_none() && delegation::goes_on(&run.chain).await? {
        return Ok(());
    }

    let (failure, note) = if status == RunStatus::Completed {
        (None, error)
    } else {
        (error, None)
    };
    let first = match told {
        Some(told) => told,
        None => delegation::beginning(run).await?,
    };
    let speaker = match status {
        RunStatus::Completed => subagents::speaker(run).await?,
        _ => None,
    };
    let run = speaker.as_ref().unwrap_or(run);

    match run.room.in_group() {
        Some(group_id) => group_done(&first, group_id, nano, account, failure).await,
        None => nano_done(run, &first, nano, account, failure, note).await,
    }
}

/// Tell about what a nano keeps at. However long each run took, only this says what's worth a word.
async fn about_goal(run: &Run, nano: &Nano, account: Option<TelegramAccount>, news: News) -> laravel::Result<()> {
    let hears = notify(run, nano).await?;
    let is_wanted = match news {
        News::Quiet => false,
        News::NeedsYou(_) => hears != Notify::Nothing,
        News::StillAtIt | News::Done => hears == Notify::Everything,
    };

    if !is_wanted {
        return Ok(());
    }

    let (what, plainly) = match news {
        News::NeedsYou(_) => ("needs you", "A nano needs you."),
        News::Done => ("done", "A nano is done."),
        News::StillAtIt | News::Quiet => ("still at it", "A nano is still at it."),
    };
    let (came_to, question) = match news {
        // The note is only the question, without its options...
        News::NeedsYou(note) => match questions::to_tell(run).await? {
            Some(question) if question.text == note.trim() => (in_brief(&question), Some(question)),
            _ => (note, None),
        },
        _ => (last_words(run, nano).await?, None),
    };
    let done = Done {
        chat: run.chat(),
        name: name_in(nano, run.room).await?,
        what: what.to_owned(),
        plainly,
        came_to,
        question,
    };

    tell(run.into(), nano, account, &done).await
}

async fn last_words(run: &Run, nano: &Nano) -> laravel::Result<String> {
    let said = answers::said(nano, run.id, 0).await?.pop();

    Ok(said.map(|said| said.content).unwrap_or_default())
}

/// Tell about work in a nano's own chat, which began with `first`. It failed, or there may be something
/// to note about how it went.
async fn nano_done(
    run: &Run,
    first: &Run,
    nano: &Nano,
    account: Option<TelegramAccount>,
    error: Option<&str>,
    note: Option<&str>,
) -> laravel::Result<()> {
    let came_to = match error {
        Some(error) => error.to_owned(),
        None => last_words(run, nano).await?,
    };
    let reached_limit = run.reached_limit && error.is_none();
    let is_routine = first.trigger == Trigger::Routine;
    // It may be from an earlier run of the same work, when this one has nothing to add...
    let question = match error {
        Some(_) => None,
        None => questions::to_tell(run).await?,
    };

    if question.is_none()
        && is_routine
        && first.may_pass
        && error.or(note).is_none()
        && !reached_limit
        && routine_runs::has_nothing(run, nano).await?
    {
        return Ok(());
    }

    let sent_on = match &account {
        Some(account) => {
            reports_to_telegram(first).await? && !(came_to.is_empty() && question.is_none()) && {
                let mut text = Rich::default();
                text.push_bold(&format!(
                    "{}: {}{}",
                    nano.name,
                    first.routine_name.as_deref().unwrap_or("Routine"),
                    if reached_limit { " (got stuck)" } else { "" }
                ));
                text.push("\n");
                text.append(Rich::markdown(&came_to));
                if let Some(note) = note {
                    text.push(&format!("\n\n{note}"));
                }
                replies::send(account, nano, run.chat(), &text).await?;

                let mut made = answers::made(nano, run.id, 0).await?;
                let is_new = |question: &&Question| made.questions.iter().all(|asked| asked.id != question.id);
                let from_before = question.iter().find(is_new).cloned();
                made.questions.extend(from_before);
                replies::send_cards(account, nano, run.chat(), &made).await?;

                true
            }
        }
        None => false,
    };

    if let Some(question) = question {
        return ask(first, run.chat(), nano, account.filter(|_| !sent_on), &question).await;
    }

    // It began long before the run did...
    let is_expected = is_routine
        || matches!(
            first.trigger,
            Trigger::Meeting | Trigger::Call | Trigger::Command | Trigger::Inbox
        );

    if !(is_expected || is_long(first)) || notify(first, nano).await? != Notify::Everything {
        return Ok(());
    }

    let done = Done {
        chat: run.chat(),
        name: name_in(nano, run.room).await?,
        what: match (&first.routine_name, error) {
            (Some(name), None) if reached_limit => format!("{name} (got stuck)"),
            (Some(name), _) => name.clone(),
            (None, None) if reached_limit => "got stuck".to_owned(),
            (None, None) => "done".to_owned(),
            (None, Some(_)) => "couldn’t finish".to_owned(),
        },
        plainly: match (is_routine, error) {
            (true, None) if reached_limit => "A routine got stuck, so it may not be done.",
            (false, None) if reached_limit => LIMITED,
            (true, None) => "A routine has something for you.",
            (true, Some(_)) => "A routine failed.",
            (false, None) => "A nano is done.",
            (false, Some(_)) => FAILED,
        },
        came_to,
        question: None,
    };

    tell(run.into(), nano, account.filter(|_| !sent_on), &done).await
}

/// Tell someone that a nano can't go on well before they've answered it. However short the work was, it's of no use
/// until they know.
async fn ask(
    first: &Run,
    chat: ChatId,
    nano: &Nano,
    account: Option<TelegramAccount>,
    question: &Question,
) -> laravel::Result<()> {
    if notify(first, nano).await? == Notify::Nothing {
        return Ok(());
    }

    let done = Done {
        chat,
        name: name_in(nano, question.room).await?,
        what: "has a question".to_owned(),
        plainly: "A nano has a question for you.",
        came_to: in_brief(question),
        question: Some(question.clone()),
    };

    tell(first.into(), nano, account, &done).await
}

/// Tell about a group that's done with a message, with the last thing that someone said there. `last`
/// is the nano that finished last, which may have had nothing to add.
async fn group_done(
    first: &Run,
    group_id: u64,
    last: &Nano,
    account: Option<TelegramAccount>,
    error: Option<&str>,
) -> laravel::Result<()> {
    if let Some(question) = questions::to_tell(first).await?
        && let Some(asker) = Nano::find(question.nano_id).await?
    {
        return ask(first, ChatId::Group(group_id), &asker, account, &question).await;
    }

    if !is_long(first) {
        return Ok(());
    }

    let mut replies = GroupMessage::query()
        .filter(GroupMessage::group_id.eq(group_id))
        .filter(GroupMessage::id.gt(first.group_message_id.unwrap_or_default()))
        .filter(GroupMessage::nano_id.is_not_null())
        // Nanos may have answered others there meanwhile...
        .filter(GroupMessage::user_id.eq(first.user_id))
        .order_by(GroupMessage::id.desc())
        .limit(20)
        .get()
        .await?;
    let limited = at_their_limit(first, group_id).await?;
    let has_reached = |nano_id: Option<u64>| nano_id.is_some_and(|id| limited.contains(&id));
    // Whoever may not be done matters more than whoever spoke last...
    replies.sort_by_key(|reply| !has_reached(reply.nano_id));
    let mut found = None;

    // Each nano has its own choice of what they hear...
    for reply in replies {
        if let Some(id) = reply.nano_id
            && let Some(nano) = Nano::find(id).await?
            && notify(first, &nano).await? == Notify::Everything
        {
            found = Some(if limited.contains(&id) {
                (nano, reply.text, "got stuck", LIMITED)
            } else {
                (nano, reply.text, "done", "A nano is done.")
            });
            break;
        }
    }

    let hears_failures = notify(first, last).await? == Notify::Everything;
    let failed = error.filter(|_| hears_failures);
    let found = found.or_else(|| failed.map(|error| (last.clone(), error.to_owned(), "couldn’t finish", FAILED)));

    let Some((nano, came_to, what, plainly)) = found else {
        return Ok(());
    };

    let done = Done {
        chat: ChatId::Group(group_id),
        name: name_in(&nano, Room::group(group_id)).await?,
        what: what.to_owned(),
        plainly,
        came_to,
        question: None,
    };

    tell(first.into(), &nano, account, &done).await
}

/// The nanos whose latest work on a message in a group used all its steps.
async fn at_their_limit(first: &Run, group_id: u64) -> laravel::Result<Vec<u64>> {
    let runs = Run::query()
        .filter(Run::chain.eq(first.chain.as_str()))
        .filter(Run::room.eq(&Room::group(group_id)))
        .filter(Run::nanos_own())
        .order_by(Run::id.asc())
        .get()
        .await?;
    let latest: HashMap<u64, bool> = runs.into_iter().map(|run| (run.nano_id, run.reached_limit)).collect();

    Ok(latest
        .into_iter()
        .filter_map(|(id, reached)| reached.then_some(id))
        .collect())
}

/// Automatic backups stopped working. Only whoever runs the install hears it. Call it in the transaction
/// that saves they were told.
pub async fn backup_failed(user: &User, problem: &str) -> laravel::Result<()> {
    about_backups(user, "Automatic backup failed", "An automatic backup failed.", problem).await
}

/// Automatic backups work, but some nanos' files are gone.
pub async fn backup_misses_files(user: &User, problem: &str) -> laravel::Result<()> {
    let what = "An automatic backup doesn’t have all nanos’ files.";

    about_backups(user, "Files are missing in a backup", what, problem).await
}

async fn about_backups(user: &User, title: &str, what: &str, problem: &str) -> laravel::Result<()> {
    let notice = push::Notice {
        title: title.to_owned(),
        body: problem.to_owned(),
        tag: "backup",
    };

    tell_about(user, BACKUPS, &messaging::backups_address(), what, notice).await
}

/// Someone reached a limit they set for all of their nanos, or for this one. Call it in the transaction
/// that saves they were told.
pub async fn limit_reached(user: &User, nano: Option<&Nano>, hold: &Hold) -> laravel::Result<()> {
    let (path, address) = match nano {
        Some(nano) => (
            ChatId::Nano(nano.id).path(),
            messaging::chat_address(ChatId::Nano(nano.id)),
        ),
        None => (messaging::USAGE.to_owned(), messaging::usage_address()),
    };
    let notice = push::Notice {
        title: nano.map_or_else(
            || "Spending limit reached".to_owned(),
            |nano| format!("{} reached its spending limit", nano.name),
        ),
        body: hold.reason().into_owned(),
        tag: "limit",
    };

    tell_about(user, &path, &address, "You reached a spending limit.", notice).await
}

/// What people hear about a key when names are private.
const ABOUT_A_KEY: &str = "A key or sign-in of yours needs you.";

/// A model's provider stopped taking someone's key. `goes_on` is whether their nanos have a backup model. Call it in
/// the transaction that saves it.
pub async fn key_ended(
    user: &User,
    connection: &ModelConnection,
    goes_on: bool,
    has_routines: bool,
) -> laravel::Result<()> {
    let name = models::label(connection);
    let is_plan = connection.provider == Provider::ChatGpt;
    let mut body = if is_plan {
        "OpenAI ended it. Your nanos don’t use your plan until you sign in again.".to_owned()
    } else {
        format!("{name} turned it down. Your nanos don’t use it until you replace it.")
    };

    if goes_on {
        body.push_str(" Meanwhile they work with your backup model.");
    } else if has_routines {
        body.push_str(ROUTINES_FAIL);
    }

    let title = if is_plan {
        "Your sign-in to ChatGPT ended".to_owned()
    } else {
        format!("Your {name} key stopped working")
    };

    about_a_key(user, models::PROVIDERS, title, body).await
}

/// The same for an app.
pub async fn sign_in_ended(user: &User, server: &McpServer, has_routines: bool) -> laravel::Result<()> {
    let has_key = matches!(server.sign_in, SignIn::Token | SignIn::Header);
    let (title, what) = if has_key {
        (format!("Your key for {} stopped working", server.name), "replace it")
    } else {
        (format!("Your sign-in to {} ended", server.name), "sign in again")
    };
    let mut body = format!("Your nanos can’t use {} until you {what}.", server.name);

    if has_routines {
        body.push_str(ROUTINES_FAIL);
    }

    about_a_key(user, &format!("/settings/connections/{}", server.id), title, body).await
}

/// A key failed a few times in a row, and nobody knows why. `service` is who turned it down.
pub async fn keeps_failing(user: &User, name: &str, service: &str, path: &str) -> laravel::Result<()> {
    let body = format!(
        "{service} turned it down a few times in a row. See there what it may do, or replace it. If this goes on, \
         your nanos stop using it."
    );

    about_a_key(user, path, format!("Your {name} keeps failing"), body).await
}

const ROUTINES_FAIL: &str = " Your routines stay on, but those that need it fail until then.";

/// A key ends in a few days. `name` says which, without anything of the key itself.
pub async fn ends_soon(user: &User, name: &str, at: Option<Timestamp>, path: &str) -> laravel::Result<()> {
    let Some(at) = at else {
        return Ok(());
    };
    let day = at.to_zoned_datetime(user.zone()).strftime("%-d %B").to_string();
    let body = "Make a new one and replace it before then, so your nanos can go on working.".to_owned();

    about_a_key(user, path, format!("Your {name} ends on {day}"), body).await
}

async fn about_a_key(user: &User, path: &str, title: String, body: String) -> laravel::Result<()> {
    // Where there's no title, the first line has to say which one it is...
    let what = if user.private_notifications {
        ABOUT_A_KEY
    } else {
        &title
    };
    let notice = push::Notice {
        title: title.clone(),
        body,
        tag: "key",
    };

    tell_about(user, path, &messaging::settings_address(path), what, notice).await
}

/// Tell someone about something that isn't one chat's. `what` says it without giving anything away.
async fn tell_about(user: &User, path: &str, address: &str, what: &str, notice: push::Notice) -> laravel::Result<()> {
    let notice = tell_apps(user, address, what, notice).await?;

    push::queue_for_page(user, path, &notice).await
}

/// Tell someone in the chat apps they linked. Returns what their browsers may show of it.
async fn tell_apps(user: &User, address: &str, what: &str, mut notice: push::Notice) -> laravel::Result<push::Notice> {
    let is_private = user.private_notifications;
    let account = accounts::of(user.id).await?;

    if let Some(account) = account.filter(|account| account.notices && !account.blocked) {
        let reason = if is_private { "" } else { &notice.body };
        let text = [what, reason, address].join("\n");
        replies::tell(account.telegram_id, &text.replace("\n\n", "\n")).await?;
    }

    if is_private {
        notice.title.clone_from(&laravel::config().app.name);
        what.clone_into(&mut notice.body);
    } else {
        notice.body = shorten(&notice.body);
    }

    chat_apps::replies::notify(user.into(), None, &notice.title, &notice.body, address, &[], None).await?;

    Ok(notice)
}

/// A mail that someone said yes to didn't get out, or nobody knows. It was written in `room`, `mail` is its number, and
/// `problem` says what happened. Call it in the transaction that saves it.
pub async fn mail_unsent(user: &User, nano: &Nano, room: Room, mail: u64, problem: &str) -> laravel::Result<()> {
    if nano_choices::of(nano, user).await?.notify != Notify::Everything {
        return Ok(());
    }

    let chat = room.chat(nano.id);
    let from = match side_chats::name_of(room).await? {
        Some(chat) => format!(" from {chat}"),
        None => String::new(),
    };
    let notice = push::Notice {
        title: format!("{}’s mail{from} may not have arrived", nano.name),
        body: problem.to_owned(),
        tag: "mail",
    };
    // Where there's no title, the first line has to say whose it is...
    let what = if user.private_notifications {
        "A nano’s mail may not have arrived."
    } else {
        &notice.title.clone()
    };
    let address = messaging::chat_address(chat);
    let notice = tell_apps(user, &address, what, notice).await?;

    push::queue_for_mail(user, nano, chat, mail, &notice).await
}

/// Work that's done, for whoever isn't looking.
struct Done {
    chat: ChatId,
    name: String,
    what: String,
    /// What to say when names and words are private.
    plainly: &'static str,
    came_to: String,
    /// What it asks with options, if that's the news. `came_to` has it in brief.
    question: Option<Question>,
}

async fn tell(person: Person, nano: &Nano, account: Option<TelegramAccount>, done: &Done) -> laravel::Result<()> {
    if is_open(person, done.chat).await? {
        return Ok(());
    }

    let is_private = User::find_or_fail(person.id()).await?.private_notifications;
    let preview = shorten(&previews::plain(&done.came_to));

    if let Some(account) = account.filter(|account| account.notices) {
        let mut text = Rich::default();

        if !is_private {
            text.push_bold(&title(&done.name, &done.what, false));
            text.push("\n");
        }

        match &done.question {
            Some(question) if !is_private => {
                telegram::questions::ask(&account, nano, question, text, true).await?;
            }
            _ => {
                text.push(if is_private { done.plainly } else { &preview });
                text.push(&format!("\n{}", messaging::chat_address(done.chat)));
                replies::send(&account, nano, done.chat, &text).await?;
            }
        }
    }

    let title = title(&done.name, &done.what, is_private);
    let body = if is_private || preview.is_empty() {
        done.plainly.to_owned()
    } else {
        preview
    };
    let address = messaging::chat_address(done.chat);
    let question = done.question.as_ref().filter(|_| !is_private);
    chat_apps::replies::notify(person, Some(nano), &title, &body, &address, &[], question).await?;

    push::queue(
        person,
        nano,
        done.chat,
        &push::Notice {
            title,
            body,
            tag: "done",
        },
    )
    .await
}

/// Whether it took so long that its owner may have gone, waiting included.
fn is_long(first: &Run) -> bool {
    laravel::now().timestamp().duration_since(first.created_at) >= LONG
}

/// Their Telegram account, unless they blocked the bot.
async fn reachable(run: &Run) -> laravel::Result<Option<TelegramAccount>> {
    let account = accounts::of(run.user_id).await?;

    Ok(account.filter(|account| !account.blocked))
}

/// What to call a nano in a chat. Anywhere but in its main one, that says which.
async fn name_in(nano: &Nano, room: Room) -> laravel::Result<String> {
    Ok(match side_chats::name_of(room).await? {
        Some(chat) => format!("{} in {chat}", nano.name),
        None => nano.name.clone(),
    })
}

fn title(name: &str, what: &str, is_private: bool) -> String {
    if is_private {
        laravel::config().app.name.clone()
    } else {
        format!("{name}: {what}")
    }
}

/// What the run's person wants to hear about this nano.
async fn notify(run: &Run, nano: &Nano) -> laravel::Result<Notify> {
    Ok(nano_choices::of(nano, run).await?.notify)
}

/// Whether this person has a chat, or everything that waits for them, open.
async fn is_open(person: impl Into<Person>, page: impl Into<Looking>) -> laravel::Result<bool> {
    Ok(laravel::resolve::<Watchers>().await?.is_watched(person, page))
}

async fn reports_to_telegram(run: &Run) -> laravel::Result<bool> {
    match run.routine_id {
        Some(id) => Ok(Routine::find(id).await?.is_some_and(|routine| routine.to_telegram)),
        None => Ok(false),
    }
}

/// A question with its options, so short that a notice has room for all of them.
fn in_brief(question: &Question) -> String {
    let options: Vec<_> = question
        .options
        .iter()
        .map(|option| cut(&option.label, OPTION_CHARS))
        .collect();
    let options = format!(" ({})", options.join(" / "));

    // The dot that says it's cut takes some room too...
    cut(&question.text, PREVIEW_CHARS - options.chars().count() - 1) + &options
}

fn shorten(text: &str) -> String {
    crate::services::hidden::reveal(&cut(text, PREVIEW_CHARS))
}

fn cut(text: &str, most: usize) -> String {
    let mut short: String = text.chars().take(most).collect();

    if short.len() < text.len() {
        short.push('…');
    }

    short
}
