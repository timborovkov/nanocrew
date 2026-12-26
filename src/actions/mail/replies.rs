use super::{accounts, mailbox, outbox};
use crate::actions::messaging::answers::{self, Origin};
use crate::actions::messaging::written::{self, escaped, link};
use crate::actions::messaging::{approval_address, chat_address};
use crate::models::{IncomingMail, MailAccount, Mailbox, MessageRequest, Nano, Run, RunStatus, User};

/// How long an answer may be. The rest is in the app.
const MAX_CHARS: usize = 20_000;

/// Their account and the mailbox to answer from, if they wrote by mail and there still is one.
async fn reachable(run: &Run) -> laravel::Result<Option<(MailAccount, Mailbox)>> {
    let Some(account) = accounts::of(run.user_id).await? else {
        return Ok(None);
    };

    Ok(mailbox::current().await?.map(|mailbox| (account, mailbox)))
}

/// Tell whoever wrote by mail that a run waits for them. It says nothing about what for, because a mail
/// can't answer that and others may read it.
pub async fn ask(run: &Run, nano: &Nano) -> laravel::Result<()> {
    let Some((account, mailbox)) = reachable(run).await? else {
        return Ok(());
    };
    let requests = answers::unanswered(Origin::Mail(account.id)).await?;
    let requests = answers::waiting_for(run, requests).await?;

    if requests.is_empty() {
        return Ok(());
    }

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

    for mail in mails(&requests).await? {
        outbox::put_answer(&mailbox, &account, &mail, mail_nano(run, nano), &text).await?;
    }

    Ok(())
}

/// The nano a mail about a run is from, if that's the one they wrote to. What another one asks on its way
/// isn't in its name, or an answer would go to that.
fn mail_nano<'a>(run: &Run, nano: &'a Nano) -> Option<&'a Nano> {
    (run.exchange_id.is_none() && run.group_id.is_none()).then_some(nano)
}

/// Answer the mails that a run took care of. Returns whether there were any.
pub async fn answer(run: &Run, nano: &Nano, status: RunStatus, error: Option<&str>) -> laravel::Result<bool> {
    let Some((account, mailbox)) = reachable(run).await? else {
        return Ok(false);
    };
    let requests = answers::unanswered(Origin::Mail(account.id)).await?;
    let Some(answer) = answers::answer(run, nano, requests, status, error).await? else {
        return Ok(false);
    };
    let text = written::answer(&answer, nano, &chat_address(run.chat()), MAX_CHARS);

    // They stopped it themselves...
    if text.is_empty() {
        return Ok(true);
    }

    for mail in mails(&answer.requests).await? {
        outbox::put_answer(&mailbox, &account, &mail, Some(nano), &text).await?;
    }

    Ok(true)
}

/// The mails these came from, each once.
async fn mails(requests: &[MessageRequest]) -> laravel::Result<Vec<IncomingMail>> {
    let mut ids: Vec<_> = requests.iter().filter_map(|request| request.mail_id).collect();
    ids.dedup();

    IncomingMail::query()
        .filter(IncomingMail::id.is_in(ids))
        .order_by(IncomingMail::id.asc())
        .get()
        .await
}
