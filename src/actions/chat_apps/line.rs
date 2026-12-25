use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use laravel::container::singleton;
use laravel::task;
use laravel::time::SignedDuration;
use serde_json::Value;
use tokio::task::JoinHandle;
use tokio::time::timeout;

use super::{inbox, setup};
use crate::models::{ChatAccount, ChatApp, ChatKind};
use crate::services::chat_apps::{Api, Refusal};
use crate::services::chat_line::{Caller, Line, News};

/// The apps that we listen to. The others call us, or are asked.
const LISTENED_TO: [ChatKind; 2] = [ChatKind::Slack, ChatKind::Lark];

/// How far to look back for what came while nobody listened. Nobody expects an answer to anything older.
const LOOK_BACK: SignedDuration = SignedDuration::from_hours(24);

/// How long an old line may go on once there's a new one. The other side closes it much earlier.
const FADE_OUT: Duration = Duration::from_secs(30);

/// How long the other side has to say that a new line works.
const GREETS_WITHIN: Duration = Duration::from_secs(30);

/// How long to wait after a line couldn't be opened.
const AGAIN_AFTER: SignedDuration = SignedDuration::from_secs(5);

/// The lines that are open right now, at most one for each app.
#[derive(Default)]
pub struct OpenLines(Mutex<HashMap<ChatKind, Listener>>);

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
async fn open_lines() -> laravel::Result<OpenLines> {
    Ok(OpenLines::default())
}

/// See that the lines are open, with the keys there are now. A tick calls it once a second.
pub async fn keep_open() -> laravel::Result<()> {
    for kind in LISTENED_TO {
        let app = setup::current(kind).await?;
        let open = laravel::resolve::<OpenLines>().await?;

        see_to(kind, app, &open);
    }

    Ok(())
}

fn see_to(kind: ChatKind, app: Option<ChatApp>, open: &OpenLines) {
    let mut open = open.0.lock().unwrap_or_else(PoisonError::into_inner);

    let Some(app) = app else {
        open.remove(&kind);

        return;
    };

    if open
        .get(&kind)
        .is_some_and(|open| open.tokens == app.encrypted_tokens && !open.task.is_finished())
        || app.listen_after.is_some_and(|after| after > laravel::now().timestamp())
    {
        return;
    }

    let tokens = app.encrypted_tokens.clone();
    let listening = task::spawn(async move {
        let listened = match setup::api(&app).await {
            Ok(Some(Api::Slack(api))) => listen(&app, &api).await,
            Ok(Some(Api::Lark(api))) => listen(&app, &api).await,
            Ok(_) => wait(&app, setup::PAUSE).await,
            Err(error) => Err(error),
        };

        if let Err(error) = listened {
            laravel::report(error);
        }
    });

    open.insert(
        kind,
        Listener {
            tokens,
            task: listening,
        },
    );
}

/// Listen until the line is dead. The next tick opens another.
async fn listen<C: Caller>(app: &ChatApp, api: &C) -> laravel::Result<()> {
    loop {
        let mut line = match api.open().await {
            Ok(line) => line,
            Err(Refusal::TooFast { seconds }) => {
                let seconds = i64::try_from(seconds).unwrap_or(60).clamp(1, 3_600);

                return wait(app, SignedDuration::from_secs(seconds)).await;
            }
            Err(refusal) => {
                let needs_someone = setup::note_refusal(app.kind, &refusal).await?;

                return wait(app, if needs_someone { setup::PAUSE } else { AGAIN_AFTER }).await;
            }
        };

        match hear(app, api, &mut line).await? {
            // Something may still come in on this one until the next is open...
            Ended::Closing => {
                let app = app.clone();

                task::spawn(async move {
                    timeout(FADE_OUT, async {
                        while let Some(news) = line.next().await {
                            if let News::Event { receipt, payload } = news {
                                take::<C, _>(&app, &mut line, &receipt, &payload).await?;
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
pub async fn hear<C: Caller, L: Line>(app: &ChatApp, api: &C, line: &mut L) -> laravel::Result<Ended> {
    // Slack also takes a line that nothing will ever come in on...
    let mut news = timeout(GREETS_WITHIN, line.next()).await.unwrap_or_default();

    while let Some(came) = news {
        match came {
            News::Open => {
                setup::note(app.kind, None).await?;
                catch_up(app, api).await?;
            }
            News::Event { receipt, payload } => {
                if take::<C, _>(app, line, &receipt, &payload).await?.is_none() {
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
async fn take<C: Caller, L: Line>(
    app: &ChatApp,
    line: &mut L,
    receipt: &str,
    payload: &Value,
) -> laravel::Result<Option<()>> {
    if let Some(message) = C::read(app, payload) {
        inbox::receive(app, &message).await?;

        // Lark doesn't say whether it was told to use the line, but now it was...
        if app.heard_at.is_none()
            && let Some(now) = setup::current(app.kind).await?
        {
            setup::note_heard(now).await?;
        }
    }

    Ok(line.confirm(receipt).await)
}

/// Read what people wrote while no line was open, such as during a restart. Nobody promises to send
/// it again.
async fn catch_up<C: Caller>(app: &ChatApp, api: &C) -> laravel::Result<()> {
    let earliest = (laravel::now().timestamp() - LOOK_BACK).as_second().to_string();
    let accounts = ChatAccount::query()
        .filter(ChatAccount::kind.eq(app.kind))
        .get()
        .await?;

    for account in accounts {
        let from = account.read_up_to.clone().max(earliest.clone());

        // It's only a second chance, so it doesn't matter much if it fails...
        for message in api.since(&account.chat, &from).await.unwrap_or_default() {
            if message.sender == account.sender {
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
