use super::{accounts, outbox};
use crate::actions::messaging::answers::{self, Answer, Made, Origin};
use crate::actions::messaging::written::{self, escaped, link};
use crate::actions::messaging::{approval_address, chat_address};
use crate::models::{ChatAccount, ChatId, ChatKind, MessageRequest, Nano, Person, Run, RunStatus, User};
use crate::services::slack::MOST_CHARS;

/// Room for a link to the rest, and to what else there is.
const MAX_CHARS: usize = MOST_CHARS - 2_000;

/// Each text message costs, so it's the start of an answer and a link.
const MAX_CHARS_IN_A_TEXT: usize = 320;

async fn unanswered(account: &ChatAccount) -> laravel::Result<Vec<MessageRequest>> {
    answers::unanswered(Origin::Chat(account.id)).await
}

/// Tell whoever wrote from there that a run waits for them, and what it said until now. They answer in the
/// app. Returns the accounts that were told.
pub async fn ask(run: &Run, nano: &Nano) -> laravel::Result<Vec<u64>> {
    let mut told = Vec::new();

    for account in accounts::all_of(run).await? {
        let Some(so_far) = answers::said_so_far(run, nano, unanswered(&account).await?).await? else {
            continue;
        };

        // They hear it some other way, as they do about anything they didn't ask for there...
        if !accounts::is_open(&account) {
            continue;
        }

        let said = Answer {
            requests: Vec::new(),
            said: so_far.said,
            made: Made::default(),
            error: None,
        };
        say(&account, nano, run.chat(), &said).await?;

        let is_private = User::find_or_fail(run.user_id).await?.private_notifications;
        let name = if is_private {
            "A nano".to_owned()
        } else {
            escaped(&nano.name)
        };
        let text = format!(
            "{name} needs your answer before it can go on. You can only give it in the app:\n\n{}",
            link(&approval_address(run))
        );
        outbox::put(account.kind, &account.chat, &text, Some(nano.id)).await?;
        told.push(account.id);
    }

    Ok(told)
}

/// Answer the messages from there that a run took care of. Returns whether there were any.
pub async fn answer(run: &Run, nano: &Nano, status: RunStatus, error: Option<&str>) -> laravel::Result<bool> {
    let mut is_answered = false;

    for account in accounts::all_of(run).await? {
        if let Some(answer) = answers::answer(run, nano, unanswered(&account).await?, status, error).await?
            && accounts::is_open(&account)
        {
            say(&account, nano, run.chat(), &answer).await?;
            is_answered = true;
        }
    }

    Ok(is_answered)
}

/// Pass on what a nano said, with its name if that isn't who they picked.
async fn say(account: &ChatAccount, nano: &Nano, chat: ChatId, answer: &Answer) -> laravel::Result<()> {
    let most = if account.kind == ChatKind::Sms {
        MAX_CHARS_IN_A_TEXT
    } else {
        MAX_CHARS
    };
    let text = written::answer(answer, nano, &chat_address(chat), most);

    // They stopped it themselves, or it said nothing yet...
    if text.is_empty() {
        return Ok(());
    }

    let text = if account.nano_id == Some(nano.id) {
        text
    } else {
        format!("**{}**\n\n{text}", escaped(&nano.name))
    };

    outbox::put(account.kind, &account.chat, &text, Some(nano.id)).await
}

/// Send news to everywhere someone wants it, except where they were told already.
pub async fn notify(
    person: Person,
    nano: Option<&Nano>,
    title: &str,
    body: &str,
    address: &str,
    told: &[u64],
) -> laravel::Result<()> {
    let lines: Vec<_> = [format!("**{}**", escaped(title)), escaped(body), link(address)]
        .into_iter()
        .filter(|line| !line.is_empty())
        .collect();
    let text = lines.join("\n\n");
    let short = format!("{}\n{}", escaped(title), link(address));

    for account in accounts::all_of(person).await? {
        // A text message only says that there's news...
        let text = if account.kind == ChatKind::Sms { &short } else { &text };

        if account.notices && accounts::is_open(&account) && !told.contains(&account.id) {
            outbox::put(account.kind, &account.chat, text, nano.map(|nano| nano.id)).await?;
        }
    }

    Ok(())
}
