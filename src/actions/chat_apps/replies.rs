use std::mem;

use super::{accounts, outbox};
use crate::actions::messaging::answers::{self, Answer, Made, Origin};
use crate::actions::messaging::chat_address;
use crate::actions::messaging::incoming::{ASKED_ALONE, FAILED_ALONE};
use crate::actions::messaging::written::{self, escaped, link};
use crate::models::{ChatAccount, ChatId, ChatKind, MessageRequest, Nano, Person, Run, RunStatus};
use crate::services::slack::MOST_CHARS;

/// Room for a link to the rest, and to what else there is.
const MAX_CHARS: usize = MOST_CHARS - 2_000;

/// Each text message costs, so it's the start of an answer and a link.
const MAX_CHARS_IN_A_TEXT: usize = 320;

async fn unanswered(account: &ChatAccount) -> laravel::Result<Vec<MessageRequest>> {
    answers::unanswered(Origin::Chat(account.id)).await
}

/// The group or channel these messages came from, which is the same for all. Nothing private joins what's asked in one.
fn group_of(requests: &[MessageRequest]) -> Option<String> {
    requests.iter().find_map(|request| request.reply_to.clone())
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

        let group = group_of(&so_far.requests);
        let said = Answer {
            requests: Vec::new(),
            said: so_far.said,
            made: Made::default(),
            error: None,
        };
        say(&account, group.as_deref(), nano, run.chat(), &said).await?;

        if let Some(group) = &group {
            outbox::put(account.kind, group, ASKED_ALONE, None).await?;
        }

        let text = written::ask_in_app(run, nano).await?;
        outbox::put(account.kind, &account.chat, &text, Some(nano.id)).await?;
        told.push(account.id);
    }

    Ok(told)
}

/// Answer the messages from there that a run took care of. Returns whether there were any.
pub async fn answer(run: &Run, nano: &Nano, status: RunStatus, error: Option<&str>) -> laravel::Result<bool> {
    let mut is_answered = false;

    for account in accounts::all_of(run).await? {
        if let Some(mut answer) = answers::answer(run, nano, unanswered(&account).await?, status, error).await?
            && accounts::is_open(&account)
        {
            let group = group_of(&answer.requests);
            let files = if account.kind.takes_files() {
                mem::take(&mut answer.made.files)
            } else {
                Vec::new()
            };

            // Why it failed, or what there is to note, is only for them...
            if let Some(group) = &group
                && let Some(error) = answer.error.take()
            {
                outbox::put(account.kind, &account.chat, &escaped(&error), Some(nano.id)).await?;
                say(&account, Some(group), nano, run.chat(), &answer).await?;

                if status == RunStatus::Failed {
                    outbox::put(account.kind, group, FAILED_ALONE, None).await?;
                }
            } else {
                say(&account, group.as_deref(), nano, run.chat(), &answer).await?;
            }

            for file in &files {
                outbox::put_file(account.kind, group.as_deref().unwrap_or(&account.chat), file, nano).await?;
            }

            is_answered = true;
        }
    }

    Ok(is_answered)
}

/// Pass on what a nano said, with its name if that isn't who they picked. Without a group it goes to their private chat.
async fn say(
    account: &ChatAccount,
    group: Option<&str>,
    nano: &Nano,
    chat: ChatId,
    answer: &Answer,
) -> laravel::Result<()> {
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

    outbox::put(account.kind, group.unwrap_or(&account.chat), &text, Some(nano.id)).await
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
