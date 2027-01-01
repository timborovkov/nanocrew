use std::borrow::Cow;

use laravel::crypt::{decrypt_string, encrypt_string};
use laravel::db;
use laravel::model::{create, update};
use laravel::time::{SignedDuration, Timestamp};

use super::texts;
use crate::actions::devices::Login;
use crate::models::{Carrier, ChatAccount, ChatApp, ChatCode, ChatKind, ChatOutgoing, QuestionMessage, User};
use crate::services::chat_apps::{Api, Keys, Refusal};
use crate::services::feed::Feed;
use crate::services::telnyx;

pub(super) const UNREADABLE: &str = "The saved tokens can’t be read any more. Paste them again.";
pub const TURNED_OFF: &str = "Socket Mode is turned off in the Slack app. Turn it on there.";

/// How long to leave a chat app alone when something is wrong that only a person can fix.
pub const PAUSE: SignedDuration = SignedDuration::from_mins(1);

pub(super) async fn wait(app: &ChatApp, time: SignedDuration) -> laravel::Result<()> {
    ChatApp::query()
        .filter(ChatApp::id.eq(app.id))
        .filter(ChatApp::encrypted_tokens.eq(app.encrypted_tokens.clone()))
        .update()
        .listen_after(Some(laravel::now().timestamp() + time))
        .await?;

    Ok(())
}

pub async fn current(kind: ChatKind) -> laravel::Result<Option<ChatApp>> {
    ChatApp::query().filter(ChatApp::kind.eq(kind)).first().await
}

/// Whether it's still set up as it was when this was read. Every save encrypts the tokens anew.
pub async fn is_current(app: &ChatApp) -> laravel::Result<bool> {
    Ok(current(app.kind)
        .await?
        .is_some_and(|now| now.encrypted_tokens == app.encrypted_tokens))
}

/// What it takes to use it, unless that can't be read any more. That happens after `APP_KEY` changes.
pub fn keys(app: &ChatApp) -> Option<Keys> {
    Keys::read(app.kind, &decrypt_string(&app.encrypted_tokens).ok()?)
}

pub async fn api(app: &ChatApp) -> laravel::Result<Option<Api>> {
    let keys = keys(app);

    if keys.is_none() {
        note(app.kind, Some(UNREADABLE)).await?;
    }

    Ok(keys.map(Api::new))
}

/// Set it up, or give it new keys. Returns what's wrong if the other side doesn't go along with it.
pub async fn save(login: &Login, new: Keys) -> laravel::Result<Result<(), Cow<'static, str>>> {
    if let Some(problem) = new.problem() {
        return Ok(Err(problem.into()));
    }

    let kind = new.kind();
    let encrypted_tokens = encrypt_string(&new.write()?)?;
    let me = match Api::new(new.clone()).me().await {
        Ok(Ok(me)) => me,
        Ok(Err(problem)) => return Ok(Err(problem.into())),
        Err(refusal) => return Ok(Err(explain(&new, &refusal))),
    };

    // Telnyx has to know where we are, and the number it told before may be another one...
    let profile = match &new {
        Keys::Telnyx(keys) => match telnyx::Api::new(keys.clone()).hear_at(&texts::address()).await {
            Ok(Ok(profile)) => Some(profile),
            Ok(Err(problem)) => return Ok(Err(problem.into())),
            Err(refusal) => return Ok(Err(explain(&new, &refusal))),
        },
        _ => None,
    };

    if let Some(Keys::Telnyx(before)) = current(kind).await?.as_ref().and_then(keys)
        && !matches!(&new, Keys::Telnyx(new) if new.number == before.number)
    {
        stop_hearing(before, profile.as_deref()).await;
    }

    login
        .transaction(async || match current(kind).await? {
            Some(mut app) => {
                // Someone else could have the same number in another workspace...
                if app.workspace != me.workspace {
                    forget_people(kind).await?;
                }

                if (&app.workspace, &app.bot) != (&me.workspace, &me.bot) {
                    forget_messages(kind).await?;
                }

                // Another app at Meta has yet to be told where to call...
                let heard_at = app
                    .heard_at
                    .filter(|_| app.bot == me.bot && keys(&app).is_some_and(|old| old.calls_like(&new)));

                // One that was made anew comes from our current manifest...
                let buttons = if app.app == me.app {
                    app.buttons
                } else {
                    kind == ChatKind::Slack
                };

                update!(app {
                    buttons: buttons,
                    workspace: me.workspace,
                    workspace_name: me.workspace_name,
                    app: me.app,
                    bot: me.bot,
                    encrypted_tokens: encrypted_tokens,
                    problem: None::<String>,
                    send_after: None::<Timestamp>,
                    listen_after: None::<Timestamp>,
                    heard_at: heard_at,
                })
                .await
            }
            None => {
                create!(ChatApp {
                    kind: kind,
                    workspace: me.workspace,
                    workspace_name: me.workspace_name,
                    app: me.app,
                    bot: me.bot,
                    encrypted_tokens: encrypted_tokens,
                    buttons: kind == ChatKind::Slack,
                })
                .await?;

                Ok(())
            }
        })
        .await?;

    tell_everyone().await?;

    Ok(Ok(()))
}

/// Have Telnyx not call us about this number any more, except through the messaging profile that's still needed.
async fn stop_hearing(keys: telnyx::Keys, needed: Option<&str>) {
    let stopped = telnyx::Api::new(keys).stop_hearing_at(&texts::address(), needed).await;

    if stopped.is_err() {
        // We refuse what it sends anyway...
        tracing::warn!("Telnyx still sends messages to a number here");
    }
}

/// Forget it, and everyone's link to it.
pub async fn remove(app: ChatApp) -> laravel::Result<()> {
    if let Some(Keys::Telnyx(keys)) = keys(&app) {
        stop_hearing(keys, None).await;
    }

    db::transaction(async |_tx| {
        forget_people(app.kind).await?;
        forget_messages(app.kind).await?;
        app.delete().await
    })
    .await?;

    tell_everyone().await
}

async fn forget_people(kind: ChatKind) -> laravel::Result<()> {
    ChatAccount::query().filter(ChatAccount::kind.eq(kind)).delete().await?;
    ChatCode::query().filter(ChatCode::kind.eq(kind)).delete().await?;

    Ok(())
}

async fn forget_messages(kind: ChatKind) -> laravel::Result<()> {
    db::table("chat_incoming")
        .filter(db::col("kind").eq(kind))
        .delete()
        .await?;
    ChatOutgoing::query()
        .filter(ChatOutgoing::kind.eq(kind))
        .delete()
        .await?;

    let accounts = ChatAccount::query()
        .filter(ChatAccount::kind.eq(kind))
        .pluck(ChatAccount::id)
        .await?;
    QuestionMessage::query()
        .filter(QuestionMessage::chat_account_id.is_in(accounts.into_iter().map(Some)))
        .delete()
        .await?;

    Ok(())
}

/// Turn the buttons of questions on or off.
pub async fn use_buttons(mut app: ChatApp, buttons: bool) -> laravel::Result<()> {
    update!(app { buttons: buttons }).await?;

    tell_everyone().await
}

/// Write down why it doesn't work, or that it works again.
pub async fn note(kind: ChatKind, problem: Option<&str>) -> laravel::Result<()> {
    let Some(mut app) = current(kind).await? else {
        return Ok(());
    };

    if app.problem.as_deref() == problem {
        return Ok(());
    }

    update!(app {
        problem: problem.map(ToOwned::to_owned)
    })
    .await?;

    tell_everyone().await
}

/// Write down what the other side said no to, if a person has to do something about it. Returns whether they do.
pub async fn note_refusal(kind: ChatKind, refusal: &Refusal) -> laravel::Result<bool> {
    let carrier = match kind {
        ChatKind::Sms => current(kind)
            .await?
            .as_ref()
            .and_then(keys)
            .as_ref()
            .and_then(Keys::carrier),
        _ => None,
    }
    .unwrap_or_default();
    let problem: Cow<'static, str> = match refusal {
        Refusal::BadToken => match kind {
            ChatKind::Slack => "Slack doesn’t take these tokens any more. Paste new ones.",
            ChatKind::Whatsapp => "Meta doesn’t take this access token any more. Paste a new one.",
            ChatKind::Teams => "Microsoft doesn’t take this client secret any more. They run out, so make a new one.",
            ChatKind::Lark => "Lark doesn’t take this app secret any more. Paste the new one.",
            ChatKind::Sms => match carrier {
                Carrier::Twilio => "Twilio doesn’t take this auth token any more. Paste a new one.",
                Carrier::Telnyx => "Telnyx doesn’t take this API key any more. Paste a new one.",
                Carrier::Elks => "46elks doesn’t take this API password any more. Paste a new one.",
            },
        }
        .into(),
        Refusal::NotAllowed => not_allowed(kind, carrier),
        Refusal::Stuck(problem) => (*problem).into(),
        _ => return Ok(false),
    };

    note(kind, Some(&problem)).await?;

    Ok(true)
}

/// Note that something came from it.
pub async fn note_heard(mut app: ChatApp) -> laravel::Result<()> {
    if app.heard_at.is_some() {
        return Ok(());
    }

    update!(app {
        heard_at: Some(laravel::now().timestamp())
    })
    .await?;

    tell_everyone().await
}

/// Everyone's settings say where to write.
async fn tell_everyone() -> laravel::Result<()> {
    let feed = laravel::resolve::<Feed>().await?;

    for user in User::query().get().await? {
        feed.person_changed(&user);
    }

    Ok(())
}

fn not_allowed(kind: ChatKind, carrier: Carrier) -> Cow<'static, str> {
    match kind {
        ChatKind::Slack => "The Slack app may not do all it needs. Make it again with the button here.",
        ChatKind::Whatsapp => {
            "The access token may not do all it needs. Make a new one with whatsapp_business_messaging and \
            whatsapp_business_management, for a system user who may use the app and the WhatsApp account."
        }
        ChatKind::Teams => "Microsoft doesn’t allow this. See whether the bot there is still turned on.",
        ChatKind::Lark => "The Lark app may not do all it needs. Import the permissions again, and publish a version.",
        ChatKind::Sms => {
            return format!(
                "{} doesn’t allow this. See whether the account there is active.",
                carrier.name()
            )
            .into();
        }
    }
    .into()
}

fn explain(keys: &Keys, refusal: &Refusal) -> Cow<'static, str> {
    let carrier = keys.carrier().unwrap_or_default();
    let name = carrier.name();

    match (keys.kind(), refusal) {
        (kind, Refusal::NotAllowed) => return not_allowed(kind, carrier),
        (_, Refusal::Stuck(problem)) => return (*problem).into(),
        (ChatKind::Slack, Refusal::BadToken | Refusal::Rejected(_)) => {
            "Slack doesn’t know one of these tokens. Copy both again."
        }
        (ChatKind::Whatsapp, Refusal::BadToken) => {
            "Meta doesn’t take these. Copy the access token and the app secret again, both from the same app."
        }
        (ChatKind::Whatsapp, Refusal::Rejected(_)) => {
            "Meta doesn’t find that messaging account. Copy its ID again."
        }
        (ChatKind::Teams, Refusal::BadToken | Refusal::Rejected(_)) => {
            "Microsoft doesn’t know this app, tenant and secret together. Copy all three again."
        }
        (ChatKind::Teams, Refusal::TooFast { .. } | Refusal::ChatTooFast { .. }) => "Microsoft wants a short break. Try again in a minute.",
        (ChatKind::Teams, Refusal::Down) => "Microsoft can’t be reached right now. Try again in a minute.",
        (ChatKind::Lark, Refusal::BadToken | Refusal::Rejected(_)) => {
            "Lark doesn’t know this app ID and secret together. Copy both again, and see whether you picked the right one of Lark and Feishu."
        }
        (ChatKind::Lark, Refusal::TooFast { .. } | Refusal::ChatTooFast { .. }) => "Lark wants a short break. Try again in a minute.",
        (ChatKind::Lark, Refusal::Down) => "Lark can’t be reached right now. Try again in a minute.",
        (ChatKind::Sms, Refusal::BadToken | Refusal::Rejected(_)) => match carrier {
            Carrier::Twilio => "Twilio doesn’t know this account and token. Copy both again.",
            Carrier::Telnyx => "Telnyx doesn’t take this API key. Copy it again.",
            Carrier::Elks => "46elks doesn’t know this username and password. Copy both again.",
        },
        (ChatKind::Sms, Refusal::TooFast { .. } | Refusal::ChatTooFast { .. }) => {
            return format!("{name} wants a short break. Try again in a minute.").into();
        }
        (ChatKind::Sms, Refusal::Down) => {
            return format!("{name} can’t be reached right now. Try again in a minute.").into();
        }
        (ChatKind::Slack, Refusal::TooFast { .. } | Refusal::ChatTooFast { .. }) => "Slack wants a short break. Try again in a minute.",
        (ChatKind::Whatsapp, Refusal::TooFast { .. } | Refusal::ChatTooFast { .. }) => "Meta wants a short break. Try again in a minute.",
        (ChatKind::Slack, Refusal::Down) => "Slack can’t be reached right now. Try again in a minute.",
        (ChatKind::Whatsapp, Refusal::Down) => "Meta can’t be reached right now. Try again in a minute.",
    }
    .into()
}
