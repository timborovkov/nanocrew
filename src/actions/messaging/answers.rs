use laravel::ai::{ContentPart, Message, ToolResult};
use laravel::db;
use laravel::model::update;

use crate::actions::app_offers::{Offer, offered};
use crate::actions::transcripts::{self, page_in};
use crate::actions::{delegation, groups, layouts, pull_requests, questions, shared_files};
use crate::models::{
    ChatId, IncomingMail, MessageRequest, Nano, Page, PullRequest, Question, Run, RunStatus, SharedFile,
};

/// Something the nano said, exactly as it is. Whoever shows it spells out hidden characters
/// (`hidden::reveal`).
#[derive(db::FromRow)]
pub struct Said {
    pub id: u64,
    pub content: String,
}

/// What the tools in one step answered.
#[derive(db::FromRow)]
struct Step {
    id: u64,
    payload: String,
}

/// What a nano said during a run, after a message, oldest first. What it laid out is there in words.
pub async fn said(nano: &Nano, run_id: u64, after: u64) -> laravel::Result<Vec<Said>> {
    let conversation_id = nano.conversation_id.as_str();

    let mut said: Vec<Said> = db::query!(
        "SELECT id, content FROM agent_conversation_messages
        WHERE conversation_id = {conversation_id} AND id > {after} AND role = 'assistant' AND content != ''
        AND json_extract(meta, '$.run_id') = {run_id} ORDER BY id"
    )
    .select_as()
    .await?;
    // With that it says that there's nothing to say yet...
    said.retain(|said| !groups::is_pass(&said.content));
    said.extend(laid_out(nano, run_id, after).await?);
    said.sort_by_key(|said| said.id);

    Ok(said)
}

/// What a nano laid out during a run, after a message, in words.
pub async fn laid_out(nano: &Nano, run_id: u64, after: u64) -> laravel::Result<Vec<Said>> {
    let shown: Vec<_> = returned_by_step(nano, run_id, after)
        .await?
        .into_iter()
        .filter_map(|(step, result)| Some((step, layouts::shown_in(&result.name, &result.output)?)))
        .collect();
    let mut words = layouts::said_by(shown.iter().map(|(_, layout)| *layout).collect()).await?;

    Ok(shown
        .into_iter()
        .filter_map(|(id, layout)| Some((id, words.remove(&layout)?)))
        .filter(|(_, content)| !content.is_empty())
        .map(|(id, content)| Said { id, content })
        .collect())
}

/// The last thing a nano said in a run, also if that's only that there's nothing to say yet.
pub async fn last_words(nano: &Nano, run_id: u64) -> laravel::Result<Option<String>> {
    let conversation_id = nano.conversation_id.as_str();
    let said: Vec<Said> = db::query!(
        "SELECT id, content FROM agent_conversation_messages
        WHERE conversation_id = {conversation_id} AND role = 'assistant' AND content != ''
        AND json_extract(meta, '$.run_id') = {run_id} ORDER BY id DESC LIMIT 1"
    )
    .select_as()
    .await?;

    Ok(said.into_iter().next().map(|said| said.content))
}

/// What a run's tools returned after a message.
pub async fn returned(nano: &Nano, run_id: u64, after: u64) -> laravel::Result<Vec<ToolResult>> {
    let results = returned_by_step(nano, run_id, after).await?.into_iter();

    Ok(results.map(|(_, result)| result).collect())
}

/// The same, each with the message it's in.
async fn returned_by_step(nano: &Nano, run_id: u64, after: u64) -> laravel::Result<Vec<(u64, ToolResult)>> {
    let conversation_id = nano.conversation_id.as_str();
    let steps: Vec<Step> = db::query!(
        "SELECT id, payload FROM agent_conversation_messages
        WHERE conversation_id = {conversation_id} AND id > {after} AND role = 'tool'
        AND json_extract(meta, '$.run_id') = {run_id} ORDER BY id"
    )
    .select_as()
    .await?;
    let mut results = Vec::new();

    for step in steps {
        let message: Message = serde_json::from_str(&step.payload)?;

        results.extend(message.content.into_iter().filter_map(|part| match part {
            ContentPart::ToolResult(result) => Some((step.id, result)),
            _ => None,
        }));
    }

    Ok(results)
}

/// What a run left in the app that needs a link elsewhere. Titles are exactly as the nano wrote them, so
/// whoever shows one spells out hidden characters (`hidden::reveal`).
#[derive(Default)]
pub struct Made {
    /// The files it gave whoever it worked for.
    pub files: Vec<SharedFile>,
    /// The pages it made or changed.
    pub pages: Vec<Page>,
    /// The apps it offered to connect.
    pub apps: Vec<Offer>,
    /// The pull requests that came of it.
    pub pulls: Vec<PullRequest>,
    /// What it asked, with options to click.
    pub questions: Vec<Question>,
    /// Whether it laid out an answer. What that says is in `said`.
    pub has_layout: bool,
}

impl Made {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
            && self.pages.is_empty()
            && self.apps.is_empty()
            && self.pulls.is_empty()
            && self.questions.is_empty()
            && !self.has_layout
    }
}

/// What a run made after a message.
pub async fn made(nano: &Nano, run_id: u64, after: u64) -> laravel::Result<Made> {
    let results = returned(nano, run_id, after).await?;
    let ids: Vec<_> = results
        .iter()
        .filter(|result| transcripts::saves_page(&result.name))
        .filter_map(|result| page_in(&result.output))
        .collect();
    let pages = Page::query()
        .filter(Page::nano_id.eq(nano.id))
        .filter(Page::id.is_in(ids))
        .order_by(Page::id.asc())
        .get()
        .await?;
    let mut apps: Vec<Offer> = Vec::new();

    let offers = results
        .iter()
        .filter_map(|result| offered(&result.name, &result.output));

    for app in offers {
        if !apps.iter().any(|other| other.name() == app.name()) {
            apps.push(app);
        }
    }

    let calls: Vec<_> = results.iter().map(|result| result.id.as_str()).collect();
    let pulls = pull_requests::made_by(run_id, &calls).await?;

    let asked = results
        .iter()
        .filter_map(|result| questions::asked_in(&result.name, &result.output));
    let questions = Question::query()
        .filter(Question::nano_id.eq(nano.id))
        .filter(Question::id.is_in(asked.collect::<Vec<_>>()))
        .order_by(Question::id.asc())
        .get()
        .await?;

    let given = results
        .iter()
        .flat_map(|result| shared_files::given_in(&result.name, &result.output));
    let files = shared_files::given_to_owner(run_id, given.collect()).await?;

    Ok(Made {
        files,
        pages,
        apps,
        pulls,
        questions,
        has_layout: results
            .iter()
            .any(|result| layouts::shown_in(&result.name, &result.output).is_some()),
    })
}

/// Where a message came from: whatever a channel links its messages to.
#[derive(Clone, Copy)]
pub enum Origin {
    /// Someone's account there, by its ID.
    Telegram(u64),
    Mail(u64),
    Chat(u64),
}

/// The messages from one place that have no answer yet, or not all of it. A channel never gets another's,
/// or it would answer in the wrong place.
pub async fn unanswered(origin: Origin) -> laravel::Result<Vec<MessageRequest>> {
    let from_there = match origin {
        Origin::Telegram(account_id) => MessageRequest::telegram_account_id.eq(Some(account_id)),
        Origin::Chat(account_id) => MessageRequest::chat_account_id.eq(Some(account_id)),
        Origin::Mail(account_id) => {
            let mails = IncomingMail::query()
                .filter(IncomingMail::mail_account_id.eq(Some(account_id)))
                .pluck(IncomingMail::id)
                .await?;

            MessageRequest::mail_id.is_in(mails.into_iter().map(Some))
        }
    };

    MessageRequest::query()
        .filter(MessageRequest::answered.eq(false))
        .filter(from_there)
        .order_by(MessageRequest::id.asc())
        .get()
        .await
}

/// A message without its whole answer, and its run as it is now.
struct Open {
    request: MessageRequest,
    run: Run,
    /// The chain of whatever answers it, which is another's if it joined that.
    chain: String,
}

async fn open(requests: Vec<MessageRequest>) -> laravel::Result<Vec<Open>> {
    let mut open = Vec::with_capacity(requests.len());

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
        let own = ChatId::Nano(self.run.nano_id);
        let is_reply = run.conversation() == own && run.exchange_id.is_none();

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

    /// The last message that its owner has read where they wrote, or that came before theirs.
    fn seen(&self, run: &Run) -> u64 {
        self.asked(run).max(self.request.sent_up_to)
    }
}

/// What a run said until now, for whoever waits for it.
pub struct SoFar {
    /// The messages that wait for this run, the oldest first. There's always one.
    pub requests: Vec<MessageRequest>,
    /// Empty if another nano than the one they wrote to says it. That stays in the app, but its question is
    /// one that they wait for too.
    pub said: Vec<Said>,
}

/// The messages among these that wait for a run, the oldest first. It sends nothing on, so what was said
/// until now still comes with the answer.
pub async fn waiting_for(run: &Run, requests: Vec<MessageRequest>) -> laravel::Result<Vec<MessageRequest>> {
    let waiting = open(requests).await?.into_iter();

    Ok(waiting
        .filter(|open| open.is_answered_by(run) || open.led_to(run))
        .map(|open| open.request)
        .collect())
}

/// What a run said until now that wasn't sent on yet, if any of these messages waits for it.
///
/// This only returns something once, so queue it in the same transaction.
pub async fn said_so_far(run: &Run, nano: &Nano, requests: Vec<MessageRequest>) -> laravel::Result<Option<SoFar>> {
    let mut waiting = open(requests).await?;
    waiting.retain(|open| open.is_answered_by(run) || open.led_to(run));

    if waiting.is_empty() {
        return Ok(None);
    }

    let mut answered: Vec<_> = waiting.iter_mut().filter(|open| open.is_answered_by(run)).collect();
    let said = pass_on(run, nano, &mut answered).await?;

    Ok(Some(SoFar {
        requests: waiting.into_iter().map(|open| open.request).collect(),
        said,
    }))
}

/// What to send to whoever wrote, in this order. There's nothing but the messages if they stopped the run.
pub struct Answer {
    /// The messages it answers, the oldest first. There's always one.
    pub requests: Vec<MessageRequest>,
    pub said: Vec<Said>,
    pub made: Made,
    /// Why it failed, or what there is to note about how it went.
    pub error: Option<String>,
}

/// Answer the messages among these that a run took care of, if there are any. They stay open while the
/// nano waits for another, because its answer is part of theirs.
///
/// This only returns something once, so queue it in the same transaction.
pub async fn answer(
    run: &Run,
    nano: &Nano,
    requests: Vec<MessageRequest>,
    status: RunStatus,
    error: Option<&str>,
) -> laravel::Result<Option<Answer>> {
    let mut over = open(requests).await?;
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

    over.retain(|open| open.is_answered_by(run));

    // In a group, which only a pressed option leads to, it said that in its conversation there...
    let in_group = match run.group_id {
        Some(_) if !over.is_empty() => groups::present(nano, run.chat()).await?,
        _ => None,
    };
    let nano = in_group.as_ref().unwrap_or(nano);
    let asked = over.iter().map(|open| open.asked(run)).min();
    let (said, made, error) = match asked {
        Some(asked) if status != RunStatus::Stopped => (
            pass_on(run, nano, &mut over.iter_mut().collect::<Vec<_>>()).await?,
            made(nano, run.id, asked).await?,
            error.map(str::to_owned),
        ),
        _ => (Vec::new(), Made::default(), None),
    };

    MessageRequest::query()
        .filter(MessageRequest::id.is_in(ids))
        .update()
        .answered(true)
        .await?;

    Ok(asked.map(|_| Answer {
        requests: over.into_iter().map(|open| open.request).collect(),
        said,
        made,
        error,
    }))
}

async fn pass_on(run: &Run, nano: &Nano, open: &mut [&mut Open]) -> laravel::Result<Vec<Said>> {
    let Some(seen) = open.iter().map(|open| open.seen(run)).min() else {
        return Ok(Vec::new());
    };
    let said = said(nano, run.id, seen).await?;

    if let Some(last) = said.last() {
        for open in open {
            let request = &mut open.request;
            update!(request { sent_up_to: last.id }).await?;
        }
    }

    Ok(said)
}
