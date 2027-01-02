use std::future::pending;
use std::time::Duration;

use laravel::http::sse::{Event, EventStream, Sender};
use laravel::prelude::*;
use laravel::session::Session;
use tokio::select;
use tokio::time::timeout;

use crate::actions::{chat_reads, devices};
use crate::models::{ChatId, Group, GroupPolicy, Nano, NanoPolicy, SideChat, SideChatPolicy, User};
use crate::services::feed::{Feed, FeedEvent, Following};
use crate::services::watchers::{Looking, Watchers};

/// How long before a page has to say again that it's looking.
const LIFETIME: Duration = Duration::from_mins(5);

pub async fn nano(user: Option<Authenticated<User>>, session: Session, nano: Nano) -> laravel::Result<EventStream> {
    let Some(Authenticated(user)) = user else {
        return Err(laravel::abort(401));
    };

    user.authorize(NanoPolicy::manage, &nano).await?;

    watch_chat(user, &session, ChatId::Nano(nano.id), nano.space_id).await
}

pub async fn side_chat(
    user: Option<Authenticated<User>>,
    session: Session,
    chat: SideChat,
) -> laravel::Result<EventStream> {
    let Some(Authenticated(user)) = user else {
        return Err(laravel::abort(401));
    };

    user.authorize(SideChatPolicy::manage, &chat).await?;

    let space_id = Nano::find_or_fail(chat.nano_id).await?.space_id;

    watch_chat(user, &session, ChatId::Side(chat.id), space_id).await
}

pub async fn group(user: Option<Authenticated<User>>, session: Session, group: Group) -> laravel::Result<EventStream> {
    let Some(Authenticated(user)) = user else {
        return Err(laravel::abort(401));
    };

    user.authorize(GroupPolicy::manage, &group).await?;

    watch_chat(user, &session, ChatId::Group(group.id), group.space_id).await
}

pub async fn approvals(user: Option<Authenticated<User>>, session: Session) -> laravel::Result<EventStream> {
    let Some(Authenticated(user)) = user else {
        return Err(laravel::abort(401));
    };

    watch(user, &session, Looking::Approvals, None).await
}

async fn watch_chat(user: User, session: &Session, chat: ChatId, space_id: u64) -> laravel::Result<EventStream> {
    // Before the first look, so nothing that comes in between is missed...
    let news = laravel::resolve::<Feed>().await?.follow(&user).await?;

    watch(user, session, chat.into(), Some(Reading { chat, space_id, news })).await
}

/// A chat in front of someone, whose page is told when there may be something new. Only its answer marks the chat as
/// read (`chat_reads`), because a connection that broke off can look open here for minutes.
struct Reading {
    chat: ChatId,
    space_id: u64,
    news: Following,
}

impl Reading {
    async fn go_on(mut self, user: &User, sender: &Sender) -> laravel::Result<()> {
        self.tell(user, sender).await?;

        while let Some(event) = self.news.next().await? {
            let is_about_it = match (self.chat, event) {
                (ChatId::Nano(id), FeedEvent::Changed { nano_id }) => id == nano_id,
                (ChatId::Side(_), FeedEvent::Changed { .. }) => true,
                (ChatId::Group(_), FeedEvent::Changed { .. } | FeedEvent::SharedChanged) => true,
                // It may have missed something...
                (_, FeedEvent::Connected) => true,
                _ => false,
            };

            if is_about_it {
                self.tell(user, sender).await?;
            }
        }

        Ok(())
    }

    async fn tell(&self, user: &User, sender: &Sender) -> laravel::Result<()> {
        // These hear of every nano, so they only answer if something is there...
        let has_news = match self.chat {
            ChatId::Group(id) => chat_reads::unread_groups(self.space_id, user).await?.contains(&id),
            ChatId::Side(id) => chat_reads::unread_side_chats(self.space_id, user).await?.contains(&id),
            ChatId::Nano(_) | ChatId::Subagent(_) | ChatId::Guest(_) => true,
        };

        if !has_news {
            return Ok(());
        }

        sender.send(Event::new("news", Json(()))).await
    }
}

/// Held open while a page is in front of someone, so nothing notifies them about it.
async fn watch(user: User, session: &Session, page: Looking, reading: Option<Reading>) -> laravel::Result<EventStream> {
    let watching = laravel::resolve::<Watchers>().await?.watch(&user, page);
    let device_id = devices::current(session);

    Ok(EventStream::channel(async move |sender| {
        // Dropped when the page goes away, which ends it...
        let _watching = watching;
        sender.send(Event::new("watching", Json(()))).await?;

        let looks = async {
            match reading {
                Some(reading) => reading.go_on(&user, &sender).await,
                None => pending().await,
            }
        };
        let watches = async {
            select! {
                ended = devices::until_logged_out(&user, device_id) => ended,
                ended = looks => ended,
            }
        };

        timeout(LIFETIME, watches).await.unwrap_or(Ok(()))
    }))
}
