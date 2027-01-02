use futures_util::future::join_all;
use laravel::crypt::{decrypt_string, encrypt_string};
use laravel::db;
use laravel::model::{create, update};
use laravel::time::SignedDuration;
use serde_json::json;

use crate::actions::approval_queue;
use crate::actions::devices::Login;
use crate::models::{ChatId, Nano, Person, PushKey, PushMessage, PushSubscription, User};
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
    /// A new one takes the place of an older one about the same chat with the same tag.
    pub tag: &'static str,
}

/// What a browser sends to get notifications.
pub struct Subscriber<'a> {
    pub endpoint: &'a str,
    pub key: &'a str,
    pub auth: &'a str,
    pub device: &'a str,
    /// Where they're logged in with it.
    pub device_id: Option<u64>,
}

/// The key browsers subscribe with. It's made the first time someone asks for it.
pub async fn public_key() -> laravel::Result<String> {
    Ok(keys().await?.public())
}

async fn keys() -> laravel::Result<Keys> {
    db::transaction(async |_tx| {
        if let Some(saved) = PushKey::query().order_by(PushKey::id.asc()).first().await? {
            if let Ok(private) = decrypt_string(&saved.encrypted_private_key) {
                return Keys::read(&private);
            }

            // Lost when `APP_KEY` changed. Browsers that knew it have to be turned on again...
            PushSubscription::query().delete().await?;
            saved.delete().await?;
        }

        let new = Keys::generate()?;

        create!(PushKey {
            encrypted_private_key: encrypt_string(&new.private)?,
        })
        .await?;

        Keys::read(&new.private)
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
pub async fn subscribe(
    user: &User,
    login: &Login,
    from: &Subscriber<'_>,
) -> laravel::Result<Result<u64, &'static str>> {
    if let Err(problem) = Recipient::parse(from.endpoint, from.key, from.auth) {
        return Ok(Err(problem));
    }

    let id = login
        .transaction(async || {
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
                encrypted_auth: encrypt_string(from.auth)?,
                device: from.device,
                device_id: from.device_id,
            })
            .await?;

            Ok(subscription.id)
        })
        .await?;

    laravel::resolve::<Feed>().await?.person_changed(user);

    Ok(Ok(id))
}

pub async fn unsubscribe(subscription: PushSubscription) -> laravel::Result<()> {
    let person = Person::from(&subscription);
    subscription.delete().await?;
    laravel::resolve::<Feed>().await?.person_changed(person);

    Ok(())
}

/// Tell whoever a run is for something about one of a nano's chats, in every browser that asked for
/// it. It can go in a transaction, because a tick does the sending.
pub async fn queue(person: impl Into<Person>, nano: &Nano, chat: ChatId, notice: &Notice) -> laravel::Result<()> {
    let path = chat.path();

    put(person, Some(nano.id), &path, &path, notice).await
}

/// The same, but it opens `path` instead of the chat.
pub async fn queue_with_path(
    person: impl Into<Person>,
    nano: &Nano,
    chat: ChatId,
    path: &str,
    notice: &Notice,
) -> laravel::Result<()> {
    put(person, Some(nano.id), &chat.path(), path, notice).await
}

/// The same for something that isn't about one chat, such as the whole install. `path` shows it.
pub async fn queue_for_page(person: impl Into<Person>, path: &str, notice: &Notice) -> laravel::Result<()> {
    put(person, None, path, path, notice).await
}

/// The same about one mail a nano wrote in a chat, so that one about another mail doesn't take its place.
pub async fn queue_for_mail(
    person: impl Into<Person>,
    nano: &Nano,
    chat: ChatId,
    mail: u64,
    notice: &Notice,
) -> laravel::Result<()> {
    let path = chat.path();

    put(person, Some(nano.id), &format!("{path}#{mail}"), &path, notice).await
}

/// `about` is what a newer one has to share to take its place.
async fn put(
    person: impl Into<Person>,
    nano_id: Option<u64>,
    about: &str,
    path: &str,
    notice: &Notice,
) -> laravel::Result<()> {
    let person = person.into();
    // For the app's icon, which no page can keep right while the app is closed...
    let waiting = approval_queue::count(person).await?;
    let mut body = notice.body.clone();
    let payload = loop {
        let payload = json!({
            "title": notice.title,
            "body": body,
            "tag": format!("{}{about}", notice.tag),
            "url": path,
            "waiting": waiting,
        })
        .to_string();

        if payload.len() <= MOST_BYTES || body.is_empty() {
            break payload;
        }

        body.truncate(body.floor_char_boundary(body.len() / 2));
    };

    let user_id = person.id();

    let hearing = crate::actions::devices::that_hear(user_id).await?;

    for device in devices(user_id).await? {
        if !hearing.has(device.device_id) {
            continue;
        }

        create!(PushMessage {
            push_subscription_id: device.id,
            nano_id: nano_id,
            payload: payload.clone(),
        })
        .await?;
    }

    Ok(())
}

/// Drop what's still on its way to someone about nanos they can't use any more. Do it in a transaction.
pub async fn forget(person: Person, nanos: &[Nano]) -> laravel::Result<()> {
    let devices: Vec<u64> = devices(person.id()).await?.iter().map(|device| device.id).collect();
    let ids: Vec<u64> = nanos.iter().map(|nano| nano.id).collect();

    PushMessage::query()
        .filter(PushMessage::push_subscription_id.is_in(devices))
        .filter(PushMessage::nano_id.is_in(ids))
        .delete()
        .await?;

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

    let keys = keys().await?;

    // Side by side, so a push service that takes its time holds up nobody else...
    let sent = join_all(due.into_iter().map(|message| send(&keys, message))).await;

    sent.into_iter().collect()
}

async fn send(keys: &Keys, mut message: PushMessage) -> laravel::Result<()> {
    // Another one may have found out that this browser is gone...
    let Some(device) = PushSubscription::find(message.push_subscription_id).await? else {
        return Ok(());
    };
    let recipient = decrypt_string(&device.encrypted_auth)
        .ok()
        .and_then(|auth| Recipient::parse(&device.endpoint, &device.public_key, &auth).ok());
    let sent = match recipient {
        Some(recipient) => recipient.send(keys, message.payload.as_bytes()).await,
        None => Sent::Gone,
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
