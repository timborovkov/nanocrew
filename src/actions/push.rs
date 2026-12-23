use futures_util::future::join_all;
use laravel::db;
use laravel::model::{create, update};
use laravel::time::SignedDuration;
use serde_json::json;

use crate::models::{Nano, PushKey, PushMessage, PushSubscription, User};
use crate::services::feed::Feed;
use crate::services::push::{Keys, MOST_BYTES, Recipient, Sent};

/// How many browsers one person can have. The oldest makes room.
const MAX_DEVICES: usize = 20;

/// How many notifications one tick sends.
const BATCH: u64 = 20;

const MAX_ATTEMPTS: u32 = 5;

/// What a browser shows.
pub struct Notice {
    pub title: String,
    pub body: String,
    /// A new one takes the place of an older one about the same nano with the same tag.
    pub tag: &'static str,
}

/// What a browser sends to get notifications.
pub struct Subscriber<'a> {
    pub endpoint: &'a str,
    pub key: &'a str,
    pub auth: &'a str,
    pub device: &'a str,
}

/// The key browsers subscribe with. It's made the first time someone asks for it.
pub async fn public_key() -> laravel::Result<String> {
    Ok(key().await?.public_key)
}

async fn key() -> laravel::Result<PushKey> {
    db::transaction(async |_tx| {
        if let Some(key) = PushKey::query().order_by(PushKey::id.asc()).first().await? {
            return Ok(key);
        }

        let new = Keys::generate()?;

        create!(PushKey {
            public_key: new.public,
            private_key: new.private,
        })
        .await
    })
    .await
}

pub async fn devices(user_id: u64) -> laravel::Result<Vec<PushSubscription>> {
    PushSubscription::query()
        .filter(PushSubscription::user_id.eq(user_id))
        .order_by(PushSubscription::id.asc())
        .get()
        .await
}

/// Send someone's notifications to a browser. If it belonged to someone else, it's theirs now, because
/// they're the one signed in there.
pub async fn subscribe(user: &User, from: &Subscriber<'_>) -> laravel::Result<Result<u64, &'static str>> {
    if let Err(problem) = Recipient::parse(from.endpoint, from.key, from.auth) {
        return Ok(Err(problem));
    }

    let id = db::transaction(async |_tx| {
        PushSubscription::query()
            .filter(PushSubscription::endpoint.eq(from.endpoint.to_owned()))
            .delete()
            .await?;

        let devices = devices(user.id).await?;
        let extra = (devices.len() + 1).saturating_sub(MAX_DEVICES);

        for oldest in devices.into_iter().take(extra) {
            oldest.delete().await?;
        }

        let subscription = create!(PushSubscription {
            user_id: user.id,
            endpoint: from.endpoint,
            public_key: from.key,
            auth: from.auth.to_owned(),
            device: from.device,
        })
        .await?;

        Ok(subscription.id)
    })
    .await?;

    laravel::resolve::<Feed>().await?.shared_changed(user.id);

    Ok(Ok(id))
}

pub async fn unsubscribe(subscription: PushSubscription) -> laravel::Result<()> {
    let user_id = subscription.user_id;
    subscription.delete().await?;
    laravel::resolve::<Feed>().await?.shared_changed(user_id);

    Ok(())
}

/// Tell a nano's owner something, in every browser that asked for it. It can go in a transaction,
/// because a tick does the sending.
pub async fn queue(nano: &Nano, notice: &Notice) -> laravel::Result<()> {
    let mut body = notice.body.clone();
    let payload = loop {
        let payload = json!({
            "title": notice.title,
            "body": body,
            "tag": format!("{}-{}", notice.tag, nano.id),
            "url": format!("/nanos/{}", nano.id),
        })
        .to_string();

        if payload.len() <= MOST_BYTES || body.is_empty() {
            break payload;
        }

        body.truncate(body.floor_char_boundary(body.len() / 2));
    };

    for device in devices(nano.user_id).await? {
        create!(PushMessage {
            push_subscription_id: device.id,
            payload: payload.clone(),
        })
        .await?;
    }

    Ok(())
}

/// Send what's waiting. A tick calls it, so nothing is lost when the server restarts.
pub async fn deliver() -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    let due = PushMessage::query()
        .filter(PushMessage::not_before.is_null() | PushMessage::not_before.le(now))
        .order_by(PushMessage::id.asc())
        .limit(BATCH)
        .get()
        .await?;

    if due.is_empty() {
        return Ok(());
    }

    let keys = Keys::read(&key().await?.private_key)?;

    // Side by side, so a push service that takes its time holds up nobody else...
    let sent = join_all(due.into_iter().map(|message| send(&keys, message))).await;

    sent.into_iter().collect()
}

async fn send(keys: &Keys, mut message: PushMessage) -> laravel::Result<()> {
    // Another one may have found out that this browser is gone...
    let Some(device) = PushSubscription::find(message.push_subscription_id).await? else {
        return Ok(());
    };
    let sent = match Recipient::parse(&device.endpoint, &device.public_key, &device.auth) {
        Ok(recipient) => recipient.send(keys, message.payload.as_bytes()).await?,
        Err(_) => Sent::Gone,
    };

    match sent {
        Sent::Gone => return unsubscribe(device).await,
        Sent::Later(after) if message.attempts + 1 < MAX_ATTEMPTS => {
            let after = after.unwrap_or(0).clamp(10 << message.attempts, 3_600);

            return update!(message {
                attempts: message.attempts + 1,
                not_before: Some(laravel::now().timestamp() + SignedDuration::from_secs(after.cast_signed())),
            })
            .await;
        }
        Sent::Rejected(status) => {
            laravel::report(laravel::abort_with(
                502,
                format!("a push service answered a notification with {status}"),
            ));
        }
        Sent::Done | Sent::Later(_) => {}
    }

    message.delete().await
}
