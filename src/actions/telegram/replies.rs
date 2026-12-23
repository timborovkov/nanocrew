use laravel::ai::{ContentPart, Message, ToolResult};
use laravel::db;
use laravel::model::{create, update};
use serde_json::{Value, json};

use super::{chat_address, connect_address, page_address};
use crate::actions::app_offers::offered_app;
use crate::actions::delegation;
use crate::actions::pages::in_one_line;
use crate::actions::transcripts::page_in;
use crate::models::{
    ChatId, Nano, Page, Run, RunStatus, TelegramAccount, TelegramCard, TelegramOutgoing, TelegramRequest,
};
use crate::services::hidden::reveal;
use crate::services::telegram::format::Rich;

/// How many messages one reply can become. The rest is in the app.
const MAX_PARTS: usize = 10;

/// Something the nano said.
#[derive(db::FromRow)]
pub struct Said {
    pub id: u64,
    pub content: String,
}

/// What the tools in one step answered.
#[derive(db::FromRow)]
struct Step {
    payload: String,
}

/// What a nano said during a run, after a message, oldest first.
pub async fn said(nano: &Nano, run_id: u64, after: u64) -> laravel::Result<Vec<Said>> {
    let conversation_id = nano.conversation_id.as_str();

    db::query!(
        "SELECT id, content FROM agent_conversation_messages
        WHERE conversation_id = {conversation_id} AND id > {after} AND role = 'assistant' AND content != ''
        AND json_extract(meta, '$.run_id') = {run_id} ORDER BY id"
    )
    .select_as()
    .await
}

/// What a run's tools returned after a message.
async fn returned(nano: &Nano, run_id: u64, after: u64) -> laravel::Result<Vec<ToolResult>> {
    let conversation_id = nano.conversation_id.as_str();
    let steps: Vec<Step> = db::query!(
        "SELECT payload FROM agent_conversation_messages
        WHERE conversation_id = {conversation_id} AND id > {after} AND role = 'tool'
        AND json_extract(meta, '$.run_id') = {run_id} ORDER BY id"
    )
    .select_as()
    .await?;
    let mut results = Vec::new();

    for step in steps {
        let step: Message = serde_json::from_str(&step.payload)?;

        results.extend(step.content.into_iter().filter_map(|part| match part {
            ContentPart::ToolResult(result) => Some(result),
            _ => None,
        }));
    }

    Ok(results)
}

/// Say where to find the cards a run left in the app after a message, because Telegram can't show them.
pub async fn send_cards(account: &TelegramAccount, nano: &Nano, run_id: u64, after: u64) -> laravel::Result<()> {
    let results = returned(nano, run_id, after).await?;

    send_pages(account, nano, &results).await?;
    send_offers(account, nano, &results).await
}

/// Say where to connect the apps it offered.
async fn send_offers(account: &TelegramAccount, nano: &Nano, results: &[ToolResult]) -> laravel::Result<()> {
    let mut lines: Vec<String> = Vec::new();

    let offered = results
        .iter()
        .filter_map(|result| offered_app(&result.name, &result.output));

    for app in offered {
        let line = format!("Connect {}:\n{}", app.name, connect_address(app, nano));

        if !lines.contains(&line) {
            lines.push(line);
        }
    }

    if lines.is_empty() {
        return Ok(());
    }

    let text = Rich::plain(&lines.join("\n\n"));

    send(account, nano, ChatId::Nano(nano.id), &headed(account, nano, text)).await
}

/// Say where to read the pages it made or changed.
async fn send_pages(account: &TelegramAccount, nano: &Nano, results: &[ToolResult]) -> laravel::Result<()> {
    let ids: Vec<_> = results
        .iter()
        .filter(|result| matches!(result.name.as_str(), "make_page" | "change_page"))
        .filter_map(|result| page_in(&result.output))
        .collect();
    let pages = Page::query()
        .filter(Page::nano_id.eq(nano.id))
        .filter(Page::id.is_in(ids))
        .order_by(Page::id.asc())
        .get()
        .await?;

    if pages.is_empty() {
        return Ok(());
    }

    let mut text = Rich::default();

    for (index, page) in pages.iter().enumerate() {
        // The address comes first and the title is no link, so a title can't pass for the address...
        text.push(if index == 0 { "" } else { "\n\n" });
        text.push(&page_address(page));
        text.push("\n“");
        text.push_code(&reveal(&in_one_line(&page.title)));
        text.push("”");
    }

    send(account, nano, ChatId::Nano(nano.id), &headed(account, nano, text)).await
}

/// A message from Telegram that has no answer yet, or not all of it, and its run as it is now.
struct Open {
    request: TelegramRequest,
    run: Run,
    /// The chain of whatever answers it, which is another's if it joined that.
    chain: String,
}

async fn open(account: &TelegramAccount) -> laravel::Result<Vec<Open>> {
    let mut open = Vec::new();
    let requests = TelegramRequest::query()
        .filter(TelegramRequest::telegram_account_id.eq(account.id))
        .filter(TelegramRequest::answered.eq(false))
        .order_by(TelegramRequest::id.asc())
        .get()
        .await?;

    for request in requests {
        let run = Run::find_or_fail(request.run_id).await?;
        let joined = match run.joined.filter(|_| run.status == RunStatus::Steered) {
            Some(id) => Run::find(id).await?,
            None => None,
        };
        let chain = joined.map_or_else(|| run.chain.clone(), |joined| joined.chain);

        open.push(Open { request, run, chain });
    }

    Ok(open)
}

impl Open {
    /// Whether this run answers it: its own, the one it joined, or one that brings what the nano
    /// asked another for.
    fn is_answered_by(&self, run: &Run) -> bool {
        let is_reply = run.nano_id == self.run.nano_id && run.group_id.is_none() && run.exchange_id.is_none();

        self.run.id == run.id || is_reply && self.led_to(run)
    }

    /// Whether a run is part of the work on it, by whichever nano.
    fn led_to(&self, run: &Run) -> bool {
        !self.chain.is_empty() && self.chain == run.chain
    }

    /// The message in the chat that this joined a run with, or zero if it started the work.
    fn asked(&self, run: &Run) -> u64 {
        if self.run.id == run.id {
            0
        } else {
            self.run.message_id.unwrap_or_default()
        }
    }

    /// The last message that its owner has seen in Telegram, or that came before theirs.
    fn seen(&self, run: &Run) -> u64 {
        self.asked(run).max(self.request.sent_up_to)
    }
}

/// Send on what a run said until now, if Telegram waits for it. Returns whether it does. What another
/// nano says stays in the app, but its question is one that Telegram waits for too.
pub async fn said_so_far(run: &Run, nano: &Nano, account: &TelegramAccount) -> laravel::Result<bool> {
    let mut open = open(account).await?;
    let is_awaited = open.iter().any(|open| open.is_answered_by(run) || open.led_to(run));
    open.retain(|open| open.is_answered_by(run));
    pass_on(run, nano, account, open).await?;

    Ok(is_awaited)
}

/// Answer the messages from Telegram that a run took care of. Returns whether there were any. They
/// stay open while the nano waits for another, because its answer is part of theirs.
pub async fn answer(
    run: &Run,
    nano: &Nano,
    account: &TelegramAccount,
    status: RunStatus,
    error: Option<&str>,
) -> laravel::Result<bool> {
    let mut over = open(account).await?;
    over.retain(|open| {
        let is_going = matches!(
            open.run.status,
            RunStatus::Queued | RunStatus::Running | RunStatus::Waiting
        );

        open.run.nano_id == nano.id && !is_going
    });

    let mut ids = Vec::new();

    for open in &over {
        if !delegation::goes_on(&open.chain).await? {
            ids.push(open.request.id);
        }
    }

    let answered: Vec<_> = over.into_iter().filter(|open| open.is_answered_by(run)).collect();
    let mut any = !answered.is_empty();
    let asked = answered.iter().map(|open| open.asked(run)).min();

    if status != RunStatus::Stopped {
        any = pass_on(run, nano, account, answered).await?;

        if let Some(asked) = asked {
            send_cards(account, nano, run.id, asked).await?;
        }

        if let Some(error) = error.filter(|_| any) {
            send(account, nano, run.chat(), &headed(account, nano, Rich::plain(error))).await?;
        }
    }

    TelegramRequest::query()
        .filter(TelegramRequest::id.is_in(ids))
        .update()
        .answered(true)
        .await?;

    Ok(any)
}

async fn pass_on(run: &Run, nano: &Nano, account: &TelegramAccount, open: Vec<Open>) -> laravel::Result<bool> {
    let Some(seen) = open.iter().map(|open| open.seen(run)).min() else {
        return Ok(false);
    };
    let said = said(nano, run.id, seen).await?;

    for part in &said {
        send(
            account,
            nano,
            run.chat(),
            &headed(account, nano, Rich::markdown(&part.content)),
        )
        .await?;
    }

    if let Some(last) = said.last() {
        for Open { mut request, .. } in open {
            update!(request { sent_up_to: last.id }).await?;
        }
    }

    Ok(true)
}

/// Say who's talking, if that isn't who they picked.
pub fn headed(account: &TelegramAccount, nano: &Nano, text: Rich) -> Rich {
    if account.nano_id == Some(nano.id) {
        return text;
    }

    let mut headed = Rich::default();
    headed.push_bold(&nano.name);
    headed.push("\n");
    headed.append(text);

    headed
}

/// Send something a nano has to say in one of its chats, in as many messages as it takes.
pub async fn send(account: &TelegramAccount, nano: &Nano, chat: ChatId, text: &Rich) -> laravel::Result<()> {
    let mut parts = text.split();

    if parts.len() > MAX_PARTS {
        parts.truncate(MAX_PARTS - 1);
        parts.push(Rich::plain(&format!("The rest is in the app: {}", chat_address(chat))));
    }

    for part in parts {
        put(
            account.telegram_id,
            "sendMessage",
            &message(account.telegram_id, &part),
            Some(nano.id),
            None,
        )
        .await?;
    }

    Ok(())
}

/// Say something that isn't from a nano.
pub async fn tell(chat_id: i64, text: &str) -> laravel::Result<()> {
    put(
        chat_id,
        "sendMessage",
        &message(chat_id, &Rich::plain(text)),
        None,
        None,
    )
    .await
}

pub fn message(chat_id: i64, text: &Rich) -> Value {
    json!({
        "chat_id": chat_id,
        "text": text.text(),
        "entities": text.entities(),
        // Telegram would open whatever a nano links to...
        "link_preview_options": { "is_disabled": true },
    })
}

/// Queue something for Telegram. It goes out once the transaction it's in is done.
pub async fn put(
    chat_id: i64,
    method: &str,
    body: &Value,
    nano_id: Option<u64>,
    card: Option<&TelegramCard>,
) -> laravel::Result<()> {
    create!(TelegramOutgoing {
        chat_id: chat_id,
        method: method,
        body: body.to_string(),
        nano_id: nano_id,
        telegram_card_id: card.map(|card| card.id),
    })
    .await?;

    Ok(())
}
