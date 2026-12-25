use laravel::crypt::{decrypt_string, encrypt_string};
use laravel::db;
use laravel::model::{create, update};
use laravel::time::{SignedDuration, Timestamp};

use crate::actions::devices::Login;
use crate::models::{ChatAccount, ChatApp, ChatCode, ChatKind, ChatOutgoing, User};
use crate::services::feed::Feed;
use crate::services::slack::{Api, Refusal, Tokens};

const UNREADABLE: &str = "The saved tokens can’t be read any more. Paste them again.";
const BAD_TOKEN: &str = "Slack doesn’t take these tokens any more. Paste new ones.";
const NOT_ALLOWED: &str = "The Slack app may not do all it needs. Make it again with the button here.";
pub const TURNED_OFF: &str = "Socket Mode is turned off in the Slack app. Turn it on there.";

/// How long to leave Slack alone when something is wrong that only a person can fix.
pub const PAUSE: SignedDuration = SignedDuration::from_mins(1);

pub async fn current(kind: ChatKind) -> laravel::Result<Option<ChatApp>> {
    ChatApp::query().filter(ChatApp::kind.eq(kind)).first().await
}

/// Whether it's still set up as it was when this was read. Every save encrypts the tokens anew.
pub async fn is_current(app: &ChatApp) -> laravel::Result<bool> {
    Ok(current(app.kind)
        .await?
        .is_some_and(|now| now.encrypted_tokens == app.encrypted_tokens))
}

/// Slack's side of it, unless its tokens can't be read any more. That happens after `APP_KEY` changes.
pub async fn api(app: &ChatApp) -> laravel::Result<Option<Api>> {
    let tokens = decrypt_string(&app.encrypted_tokens)
        .ok()
        .and_then(|tokens| serde_json::from_str(&tokens).ok());

    if tokens.is_none() {
        note(app.kind, Some(UNREADABLE)).await?;
    }

    Ok(tokens.map(Api::new))
}

/// Set it up, or give it new tokens. Returns what's wrong if Slack doesn't go along with it.
pub async fn save(login: &Login, kind: ChatKind, tokens: Tokens) -> laravel::Result<Result<(), &'static str>> {
    if !tokens.look_right() {
        return Ok(Err(
            "Those don’t look like the two tokens. The app-level one starts with xapp-, the bot’s with xoxb-.",
        ));
    }

    let encrypted_tokens = encrypt_string(&serde_json::to_string(&tokens)?)?;
    let me = match Api::new(tokens).me().await {
        Ok(Ok(me)) => me,
        Ok(Err(problem)) => return Ok(Err(problem)),
        Err(refusal) => return Ok(Err(explain(&refusal))),
    };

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

                update!(app {
                    workspace: me.workspace,
                    workspace_name: me.workspace_name,
                    app: me.app,
                    bot: me.bot,
                    encrypted_tokens: encrypted_tokens,
                    problem: None::<String>,
                    send_after: None::<Timestamp>,
                    listen_after: None::<Timestamp>,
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
                })
                .await?;

                Ok(())
            }
        })
        .await?;

    tell_everyone().await?;

    Ok(Ok(()))
}

/// Forget it, and everyone's link to it.
pub async fn remove(app: ChatApp) -> laravel::Result<()> {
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

    Ok(())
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

/// Write down what Slack said no to, if a person has to do something about it. Returns whether they do.
pub async fn note_refusal(kind: ChatKind, refusal: &Refusal) -> laravel::Result<bool> {
    let problem = match refusal {
        Refusal::BadToken => BAD_TOKEN,
        Refusal::NotAllowed => NOT_ALLOWED,
        _ => return Ok(false),
    };

    note(kind, Some(problem)).await?;

    Ok(true)
}

/// Everyone's settings say where to write.
async fn tell_everyone() -> laravel::Result<()> {
    let feed = laravel::resolve::<Feed>().await?;

    for user in User::query().get().await? {
        feed.person_changed(&user);
    }

    Ok(())
}

fn explain(refusal: &Refusal) -> &'static str {
    match refusal {
        Refusal::BadToken | Refusal::Rejected(_) => "Slack doesn’t know one of these tokens. Copy both again.",
        Refusal::NotAllowed => NOT_ALLOWED,
        Refusal::TooFast { .. } => "Slack wants a short break. Try again in a minute.",
        Refusal::Down => "Slack can’t be reached right now. Try again in a minute.",
    }
}
