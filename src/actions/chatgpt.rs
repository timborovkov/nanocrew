//! Keeps people's ChatGPT sign-ins working.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex as Lock, PoisonError};

use laravel::model::update;
use laravel::time::ToSpan;
use laravel::{cache, task};
use tokio::sync::{Mutex, OwnedMutexGuard, oneshot};

use super::models;
use crate::models::{ModelConnection, Provider, User};
use crate::services::chatgpt::{Account, Attempt, Callback, ENDED, NotRefreshed};
use crate::services::feed::Feed;
use crate::services::providers::{Access, Refusal};

/// One for each connection whose tokens were ever changed.
static CHANGING: Lock<BTreeMap<u64, Arc<Mutex<()>>>> = Lock::new(BTreeMap::new());

const NOT_RENEWED: &str = "Nanocrew couldn't renew your ChatGPT sign-in. Try again in a minute.";

/// Hold this while a connection's saved tokens change. Each refresh token works once, so two
/// refreshes at the same time would end the sign-in.
async fn changing(connection_id: u64) -> OwnedMutexGuard<()> {
    let lock = CHANGING
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .entry(connection_id)
        .or_default()
        .clone();

    lock.lock_owned().await
}

/// A token that lasts for the next request, refreshed if needed.
pub async fn token(connection_id: u64) -> laravel::Result<Result<String, Refusal>> {
    if let Some(token) = load(connection_id).await?.as_ref().and_then(Account::fresh_token) {
        return Ok(Ok(token.to_owned()));
    }

    outlive(move || refresh(connection_id, None)).await
}

/// Another token than the one OpenAI just refused. This also finds out if the sign-in has ended.
pub async fn renew(connection_id: u64, refused: String) -> laravel::Result<Result<String, Refusal>> {
    outlive(move || refresh(connection_id, Some(refused.clone()))).await
}

/// Finish some work even if whoever asked for it goes away, because tokens that OpenAI gave out
/// and nobody saved are lost. A server that's shutting down waits for it too.
async fn outlive<T, F>(work: impl Fn() -> F) -> laravel::Result<T>
where
    T: Send + 'static,
    F: Future<Output = laravel::Result<T>> + Send + 'static,
{
    let (done, result) = oneshot::channel();
    let started = task::background({
        let work = work();

        async move {
            // Nobody may be waiting for it any more...
            let _ = done.send(work.await);

            Ok(())
        }
    });

    match started {
        Ok(()) => result.await?,
        // The server is shutting down, and already waits for the run that needs this...
        Err(_) => work().await,
    }
}

async fn refresh(connection_id: u64, refused: Option<String>) -> laravel::Result<Result<String, Refusal>> {
    let _changing = changing(connection_id).await;

    let Some(mut connection) = ModelConnection::query()
        .filter(ModelConnection::id.eq(connection_id))
        .first()
        .await?
    else {
        return Ok(Err(Refusal::key(ENDED)));
    };
    let Some(account) = open(&connection) else {
        return Ok(Err(Refusal::key(ENDED)));
    };

    // Someone else may have refreshed it while this one waited...
    if let Some(token) = account.fresh_token()
        && refused.as_deref() != Some(token)
    {
        return Ok(Ok(token.to_owned()));
    }

    let old_token = || {
        account
            .usable_token()
            .map(str::to_owned)
            .ok_or_else(|| Refusal::key(NOT_RENEWED))
    };
    // ...or found out that OpenAI doesn't answer, which can take a while each time.
    let failed = format!("chatgpt-refresh-failed-{connection_id}");

    if cache::get::<bool>(&failed).await?.is_some() {
        return Ok(old_token());
    }

    let (account, still_works) = match account.refresh().await {
        Ok(account) => (account, true),
        Err(NotRefreshed::Ended) => (account.signed_out(), false),
        Err(NotRefreshed::Unavailable) => {
            cache::put(&failed, &true, 30.seconds()).await?;

            return Ok(old_token());
        }
    };

    update!(connection {
        encrypted_key: Some(seal(&account)?),
        checked: still_works,
    })
    .await?;

    if !still_works {
        laravel::resolve::<Feed>().await?.shared_changed(connection.user_id);
    }

    Ok(account
        .usable_token()
        .map(str::to_owned)
        .ok_or_else(|| Refusal::key(ENDED)))
}

/// Finish a sign-in, and save the account once its plan has been seen to work.
pub async fn finish(
    user: User,
    attempt: Attempt,
    callback: Callback,
) -> laravel::Result<Result<ModelConnection, Refusal>> {
    outlive(move || connect(user.clone(), attempt.clone(), callback.clone())).await
}

async fn connect(
    user: User,
    attempt: Attempt,
    callback: Callback,
) -> laravel::Result<Result<ModelConnection, Refusal>> {
    let connection_id = attempt.connection_id;
    let account = match attempt.finish(callback).await {
        Ok(account) => account,
        Err(refusal) => return Ok(Err(refusal)),
    };

    let unsaved = account.clone();
    let access = Access {
        provider: Provider::ChatGpt,
        address: None,
        key: account.usable_token().map(str::to_owned),
        account: Some(account),
    };
    let connected = match access.connect().await {
        Ok(connected) => connected,
        Err(refusal) => {
            // Nothing here remembers it, so it shouldn't stay open at OpenAI. Signing in again may
            // share a session with the tokens that are still saved...
            if connection_id.is_none() {
                unsaved.revoke().await;
            }

            return Ok(Err(Refusal::address(refusal.message)));
        }
    };

    let Some(connection_id) = connection_id else {
        return models::save(&user, connected).await.map(Ok);
    };

    let _changing = changing(connection_id).await;
    let connection = ModelConnection::query()
        .filter(ModelConnection::id.eq(connection_id))
        .filter(ModelConnection::user_id.eq(user.id))
        .first()
        .await?;

    match connection {
        Some(connection) if models::replace(&connection, connected).await? => Ok(Ok(connection)),
        _ => Ok(Err(Refusal::address("This provider was removed while you signed in."))),
    }
}

/// End a sign-in at OpenAI before it's forgotten here.
pub async fn sign_out(connection: &ModelConnection) -> laravel::Result<()> {
    let _changing = changing(connection.id).await;

    if let Some(account) = load(connection.id).await?
        && !account.revoke().await
    {
        tracing::warn!("OpenAI didn't confirm that a ChatGPT sign-in was ended");
    }

    Ok(())
}

async fn load(connection_id: u64) -> laravel::Result<Option<Account>> {
    let connection = ModelConnection::query()
        .filter(ModelConnection::id.eq(connection_id))
        .first()
        .await?;

    Ok(connection.as_ref().and_then(open))
}

/// The saved account, unless it can't be read any more. That happens after `APP_KEY` changes.
pub fn open(connection: &ModelConnection) -> Option<Account> {
    let text = laravel::crypt::decrypt_string(connection.encrypted_key.as_deref()?).ok()?;

    serde_json::from_str(&text).ok()
}

pub fn seal(account: &Account) -> laravel::Result<String> {
    laravel::crypt::encrypt_string(&serde_json::to_string(account)?)
}
