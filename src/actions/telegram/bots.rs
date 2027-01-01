use laravel::crypt::{decrypt_string, encrypt_string};
use laravel::db;
use laravel::model::{create, update};
use laravel::time::{SignedDuration, Timestamp};
use tokio::sync::Mutex;

use crate::actions::devices::Login;
use crate::actions::messaging::outgoing;
use crate::models::{QuestionMessage, TelegramBot, TelegramCard, TelegramCode, TelegramOutgoing, User};
use crate::services::feed::Feed;
use crate::services::telegram::{Api, Refusal};

/// Where Telegram calls this server, if it does.
pub const WEBHOOK_ROUTE: &str = "/telegram";

const BAD_TOKEN: &str = "Telegram doesn’t take this token any more. Paste a new one.";
const UNREADABLE: &str = "The saved token can’t be read any more. Paste it again.";
const TAKEN: &str =
    "Something else uses this bot too, so messages may not arrive here. Stop it there, or make a new bot.";

/// How long to leave Telegram alone when something is wrong that only a person can fix.
const PAUSE: SignedDuration = SignedDuration::from_mins(1);

/// Hold this while telling Telegram whether to call, so that always matches what's saved.
static ARRANGING: Mutex<()> = Mutex::const_new(());

/// The bot, if someone set one up.
pub async fn current() -> laravel::Result<Option<TelegramBot>> {
    TelegramBot::query().order_by(TelegramBot::id.asc()).first().await
}

/// Whether the bot is still set up as it was when this was read. Every save encrypts the token anew.
pub async fn is_current(bot: &TelegramBot) -> laravel::Result<bool> {
    Ok(current().await?.is_some_and(|now| {
        now.id == bot.id && now.telegram_id == bot.telegram_id && now.encrypted_token == bot.encrypted_token
    }))
}

/// Where Telegram would call this server.
fn address() -> String {
    format!("{}/api{WEBHOOK_ROUTE}", laravel::config().app.url.trim_end_matches('/'))
}

/// Telegram may still call an address of this server from before, and then it can't ask. Another
/// server's address stays, because that one would go quiet without a word. Returns whether it's
/// worth asking again, or why Telegram couldn't say.
pub async fn end_old_calls(bot: &TelegramBot, api: &Api) -> laravel::Result<Result<bool, Refusal>> {
    let _arranging = ARRANGING.lock().await;

    if !is_current(bot).await? {
        return Ok(Ok(false));
    }

    let called = match api.called_address().await {
        Ok(called) => called,
        Err(refusal) => return Ok(Err(refusal)),
    };

    // Then something else asked at the same time. It may only be this server from before a restart...
    if called.is_empty() {
        return Ok(Ok(true));
    }

    if called != address() && bot.webhook_address.as_ref() != Some(&called) {
        return Ok(Ok(false));
    }

    Ok(api.stop_calling().await.map(|()| true))
}

/// Telegram's side of the bot, unless its token can't be read any more. That happens after `APP_KEY`
/// changes.
pub async fn api(bot: &TelegramBot) -> laravel::Result<Option<Api>> {
    if let Ok(token) = decrypt_string(&bot.encrypted_token) {
        return Ok(Some(Api::new(&token)));
    }

    note_problem(Some(UNREADABLE), None).await?;

    Ok(None)
}

/// Whether Telegram could call this server. It only calls encrypted addresses.
pub fn can_be_called() -> bool {
    laravel::config().app.url.starts_with("https://")
}

/// Set up a bot, or change how the current one works. Without a token it keeps the one it has.
///
/// Returns what's wrong if Telegram doesn't go along with it.
pub async fn save(login: &Login, token: Option<&str>, by_webhook: bool) -> laravel::Result<Result<(), &'static str>> {
    let _arranging = ARRANGING.lock().await;
    let current = current().await?;
    let token = match (token, &current) {
        (Some(token), _) => token.trim().to_owned(),
        (None, Some(bot)) => match decrypt_string(&bot.encrypted_token) {
            Ok(token) => token,
            Err(_) => return Ok(Err(UNREADABLE)),
        },
        (None, None) => return Ok(Err("Paste the token first.")),
    };

    if !Api::is_token(&token) {
        return Ok(Err("That doesn’t look like a token. Copy all of it from BotFather."));
    }

    let api = Api::new(&token);
    let me = match api.me().await {
        Ok(me) => me,
        Err(refusal) => return Ok(Err(explain(&refusal))),
    };
    let Some(username) = me.username else {
        return Ok(Err("Telegram didn’t say what this bot is called. Try again."));
    };

    let is_new = current.as_ref().is_none_or(|bot| bot.telegram_id != me.id);

    // It may still hold messages that were handled here before the bot was removed...
    if is_new && let Err(refusal) = api.forget_waiting().await {
        return Ok(Err(explain(&refusal)));
    }

    let secret = by_webhook.then(|| laravel::str::random(64));
    let encrypted_token = encrypt_string(&token)?;
    let encrypted_secret = secret.as_deref().map(encrypt_string).transpose()?;

    let address = address();
    let webhook_address = if by_webhook {
        Some(address.clone())
    } else {
        current
            .as_ref()
            .filter(|_| !is_new)
            .and_then(|bot| bot.webhook_address.clone())
    };

    // Save it first, because Telegram may call as soon as it knows the secret...
    login
        .transaction(async || {
            if is_new {
                forget_messages().await?;
            }

            match current {
                Some(mut bot) => {
                    update!(bot {
                        telegram_id: me.id,
                        username: username,
                        encrypted_token: encrypted_token,
                        encrypted_secret: encrypted_secret,
                        webhook_address: webhook_address,
                        problem: None::<String>,
                        send_after: None::<Timestamp>,
                        ask_after: None::<Timestamp>,
                    })
                    .await
                }
                None => {
                    create!(TelegramBot {
                        telegram_id: me.id,
                        username: username,
                        encrypted_token: encrypted_token,
                        encrypted_secret: encrypted_secret,
                        webhook_address: webhook_address,
                    })
                    .await?;

                    Ok(())
                }
            }
        })
        .await?;

    let arranged = match &secret {
        Some(secret) => api.call_back(&address, secret).await,
        None => api.stop_calling().await,
    };

    // The menu is only there to help, so it doesn't matter much if this fails...
    let _ = api.offer_commands().await;

    if arranged.is_err() && by_webhook {
        note_problem(
            Some("Telegram couldn’t be told where this server is. Save again, or let the server ask."),
            None,
        )
        .await?;

        return Ok(Err(
            "Telegram didn’t accept this server’s address. It has to be reachable from the internet.",
        ));
    }

    tell_everyone().await?;

    Ok(Ok(()))
}

/// Forget the bot. People stay linked, in case it comes back with a new token.
pub async fn remove(bot: TelegramBot) -> laravel::Result<()> {
    let _arranging = ARRANGING.lock().await;
    let api = decrypt_string(&bot.encrypted_token).ok().map(|token| Api::new(&token));

    db::transaction(async |_tx| {
        forget_messages().await?;
        TelegramCode::query().delete().await?;
        bot.delete().await
    })
    .await?;

    // If this fails, Telegram's calls are turned down from now on...
    if let Some(api) = api {
        let _ = api.stop_calling().await;
    }

    tell_everyone().await
}

/// What another bot was sent or still had to say has nothing to do with this one.
async fn forget_messages() -> laravel::Result<()> {
    db::table("telegram_updates").delete().await?;
    TelegramOutgoing::query().delete().await?;
    TelegramCard::query().delete().await?;
    QuestionMessage::query()
        .filter(QuestionMessage::telegram_account_id.is_not_null())
        .delete()
        .await?;

    Ok(())
}

/// Write down why the bot doesn't work, and leave Telegram alone for a while. Or that it works again.
pub async fn note(refusal: Option<&Refusal>) -> laravel::Result<()> {
    let problem = match refusal {
        None => None,
        Some(Refusal::BadToken) => Some(BAD_TOKEN),
        Some(Refusal::Taken) => Some(TAKEN),
        Some(_) => return Ok(()),
    };

    note_problem(problem, problem.map(|_| laravel::now().timestamp() + PAUSE)).await
}

/// Send nothing for a while, because Telegram said so.
pub async fn pause(seconds: u64) -> laravel::Result<()> {
    TelegramBot::query()
        .update()
        .send_after(Some(outgoing::paused_until(seconds)))
        .await?;

    Ok(())
}

async fn note_problem(problem: Option<&str>, until: Option<Timestamp>) -> laravel::Result<()> {
    let Some(mut bot) = current().await? else {
        return Ok(());
    };

    if bot.problem.as_deref() == problem && until.is_none() {
        return Ok(());
    }

    let is_news = bot.problem.as_deref() != problem;

    update!(bot {
        problem: problem.map(ToOwned::to_owned),
        ask_after: until,
    })
    .await?;

    if is_news {
        tell_everyone().await?;
    }

    Ok(())
}

/// Everyone's settings say which bot to write to.
async fn tell_everyone() -> laravel::Result<()> {
    let feed = laravel::resolve::<Feed>().await?;

    for user in User::query().get().await? {
        feed.person_changed(&user);
    }

    Ok(())
}

fn explain(refusal: &Refusal) -> &'static str {
    match refusal {
        Refusal::BadToken | Refusal::Rejected(_) | Refusal::Blocked => {
            "Telegram doesn’t know this token. Copy it from BotFather again."
        }
        Refusal::TooFast { .. } => "Telegram wants a short break. Try again in a minute.",
        Refusal::Taken | Refusal::Moved { .. } | Refusal::Down => {
            "Telegram can’t be reached right now. Try again in a minute."
        }
    }
}
