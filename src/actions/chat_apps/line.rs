use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use laravel::container::singleton;
use laravel::task;
use laravel::time::SignedDuration;
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::task::JoinHandle;
use tokio::time::timeout;

use super::{inbox, setup};
use crate::models::{ChatAccount, ChatApp, ChatKind};
use crate::services::chat_apps::{Api as AnyApi, Incoming, Refusal};
use crate::services::slack::Api;
use crate::services::slack::incoming;
use crate::services::slack::socket::{self, Line, News};

/// How far to look back for what came while nobody listened. Nobody expects an answer to anything older.
const LOOK_BACK: SignedDuration = SignedDuration::from_hours(24);

/// How long an old line may go on once there's a new one. Slack closes it much earlier.
const FADE_OUT: Duration = Duration::from_secs(30);

/// How long Slack has to say that a new line works.
const GREETS_WITHIN: Duration = Duration::from_secs(30);

/// How long to wait after a line couldn't be opened.
const AGAIN_AFTER: SignedDuration = SignedDuration::from_secs(5);

/// The line that's open right now, if any.
#[derive(Default)]
pub struct OpenLine(Mutex<Option<Listener>>);

struct Listener {
    /// What it was opened with.
    tokens: String,
    task: JoinHandle<()>,
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[singleton]
async fn open_line() -> laravel::Result<OpenLine> {
    Ok(OpenLine::default())
}

/// See that Slack's line is open, with the tokens there are now. A tick calls it once a second.
pub async fn keep_open() -> laravel::Result<()> {
    let app = setup::current(ChatKind::Slack).await?;
    let open = laravel::resolve::<OpenLine>().await?;
    let mut open = open.0.lock().unwrap_or_else(PoisonError::into_inner);

    let Some(app) = app else {
        *open = None;

        return Ok(());
    };

    if open
        .as_ref()
        .is_some_and(|open| open.tokens == app.encrypted_tokens && !open.task.is_finished())
        || app.listen_after.is_some_and(|after| after > laravel::now().timestamp())
    {
        return Ok(());
    }

    let tokens = app.encrypted_tokens.clone();
    let listening = task::spawn(async move {
        if let Err(error) = listen(&app).await {
            laravel::report(error);
        }
    });

    *open = Some(Listener {
        tokens,
        task: listening,
    });

    Ok(())
}

/// Listen until the line is dead. The next tick opens another.
async fn listen(app: &ChatApp) -> laravel::Result<()> {
    let Some(AnyApi::Slack(api)) = setup::api(app).await? else {
        return wait(app, setup::PAUSE).await;
    };

    loop {
        let mut line = match api.line().await {
            Ok(address) => match socket::open(&address).await {
                Some(line) => line,
                None => return wait(app, AGAIN_AFTER).await,
            },
            Err(Refusal::TooFast { seconds }) => {
                let seconds = i64::try_from(seconds).unwrap_or(60).clamp(1, 3_600);

                return wait(app, SignedDuration::from_secs(seconds)).await;
            }
            Err(refusal) => {
                let needs_someone = setup::note_refusal(app.kind, &refusal).await?;

                return wait(app, if needs_someone { setup::PAUSE } else { AGAIN_AFTER }).await;
            }
        };

        match hear(app, &api, &mut line).await? {
            // Something may still come in on this one until the next is open...
            Ended::Closing => {
                let app = app.clone();

                task::spawn(async move {
                    timeout(FADE_OUT, async {
                        while let Some(news) = line.next().await {
                            if let News::Event { receipt, payload } = news {
                                take(&app, &mut line, &receipt, &payload).await?;
                            }
                        }

                        laravel::Result::<()>::Ok(())
                    })
                    .await
                });
            }
            Ended::TurnedOff => {
                setup::note(app.kind, Some(setup::TURNED_OFF)).await?;

                return wait(app, setup::PAUSE).await;
            }
            Ended::Dead => return wait(app, SignedDuration::from_secs(1)).await,
        }
    }
}

/// Why nobody has to listen on a line any more.
#[derive(Debug, PartialEq, Eq)]
pub enum Ended {
    Closing,
    TurnedOff,
    Dead,
}

/// Save what comes in on a line, until it ends.
pub async fn hear<S: AsyncRead + AsyncWrite + Unpin>(
    app: &ChatApp,
    api: &Api,
    line: &mut Line<S>,
) -> laravel::Result<Ended> {
    // Slack also takes a line that nothing will ever come in on...
    let mut news = timeout(GREETS_WITHIN, line.next()).await.unwrap_or_default();

    while let Some(came) = news {
        match came {
            News::Open => {
                setup::note(app.kind, None).await?;
                catch_up(app, api).await?;
            }
            News::Event { receipt, payload } => {
                if take(app, line, &receipt, &payload).await?.is_none() {
                    break;
                }
            }
            News::Closing => return Ok(Ended::Closing),
            News::TurnedOff => return Ok(Ended::TurnedOff),
        }

        news = line.next().await;
    }

    Ok(Ended::Dead)
}

/// Save an event, and only then say that it arrived. Returns nothing if nobody hears that any more.
async fn take<S: AsyncRead + AsyncWrite + Unpin>(
    app: &ChatApp,
    line: &mut Line<S>,
    receipt: &str,
    payload: &Value,
) -> laravel::Result<Option<()>> {
    if let Some(message) = read(app, payload) {
        inbox::receive(app, &message).await?;
    }

    Ok(line.confirm(receipt).await)
}

fn read(app: &ChatApp, payload: &Value) -> Option<Incoming> {
    incoming::from_line(payload, &app.workspace).filter(|message| message.sender != app.bot)
}

/// Read what people wrote while no line was open, such as during a restart. Slack doesn't promise to send
/// it again.
async fn catch_up(app: &ChatApp, api: &Api) -> laravel::Result<()> {
    let earliest = (laravel::now().timestamp() - LOOK_BACK).as_second().to_string();
    let accounts = ChatAccount::query()
        .filter(ChatAccount::kind.eq(app.kind))
        .get()
        .await?;

    for account in accounts {
        let from = account.read_up_to.clone().max(format!("{earliest}.000000"));

        // It's only a second chance, so it doesn't matter much if it fails...
        for message in api.since(&account.chat, &from).await.unwrap_or_default() {
            if let Some(message) = incoming::from_chat(&message, &account.chat)
                && message.sender == account.sender
            {
                inbox::receive(app, &message).await?;
            }
        }
    }

    Ok(())
}

async fn wait(app: &ChatApp, time: SignedDuration) -> laravel::Result<()> {
    ChatApp::query()
        .filter(ChatApp::id.eq(app.id))
        .filter(ChatApp::encrypted_tokens.eq(app.encrypted_tokens.clone()))
        .update()
        .listen_after(Some(laravel::now().timestamp() + time))
        .await?;

    Ok(())
}
