use super::{accounts, mailbox, outbox};
use crate::actions::messaging::answers::{self, Answer, Origin};
use crate::actions::messaging::{chat_address, connect_address, page_address};
use crate::actions::pages::in_one_line;
use crate::models::{IncomingMail, MailAccount, Mailbox, MessageRequest, Nano, Run, RunStatus, User};
use crate::services::hidden::reveal;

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
        link(&chat_address(run.chat()))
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
    let text = written(&answer, nano, &chat_address(run.chat()));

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

/// An answer in Markdown, with a link to whatever a mail can't show.
fn written(answer: &Answer, nano: &Nano, chat: &str) -> String {
    let mut parts: Vec<String> = answer.said.iter().map(|said| said.content.trim().to_owned()).collect();
    let said = parts.join("\n\n");

    if let Some((end, _)) = said.char_indices().nth(MAX_CHARS) {
        // It may end within code, where a link would be part of that...
        let short = said[..end].rsplit_once('\n').map_or(&said[..end], |(start, _)| start);
        let is_open = short
            .lines()
            .filter(|line| line.trim_start().starts_with("```"))
            .count()
            % 2
            == 1;
        let close = if is_open { "\n```" } else { "" };

        parts = vec![
            format!("{short}{close}"),
            format!("The rest is in the app:\n{}", link(chat)),
        ];
    }

    parts.extend(answer.made.pages.iter().map(|page| {
        format!(
            "Page “{}”:\n{}",
            escaped(&in_one_line(&page.title)),
            link(&page_address(page))
        )
    }));
    parts.extend(
        answer
            .made
            .apps
            .iter()
            .map(|app| format!("Connect {}:\n{}", app.name, link(&connect_address(app, nano)))),
    );
    parts.extend(answer.error.as_deref().map(escaped));

    parts.retain(|part| !part.is_empty());
    parts.join("\n\n")
}

/// An address that can be pressed in any mail program.
fn link(address: &str) -> String {
    format!("<{address}>")
}

/// Text that Markdown shows as it is.
fn escaped(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());

    for char in reveal(text).chars() {
        if "\\`*_[]<".contains(char) {
            plain.push('\\');
        }

        plain.push(char);
    }

    plain
}
