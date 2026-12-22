//! Keeps people's ChatGPT sign-ins working.

use laravel::task;
use tokio::sync::Mutex;

use super::models;
use crate::models::{ModelConnection, Provider, User};
use crate::services::chatgpt::{Account, Attempt, Callback, ENDED, NotRefreshed};
use crate::services::providers::{Access, Refusal};

/// Held while saved tokens change. Each refresh token works once, so two refreshes at the same
/// time would end the sign-in.
static CHANGING: Mutex<()> = Mutex::const_new(());

/// A token that lasts for the next request, refreshed if needed.
pub async fn token(connection_id: u64) -> laravel::Result<Result<String, Refusal>> {
    if let Some(token) = load(connection_id).await?.as_ref().and_then(Account::fresh_token) {
        return Ok(Ok(token.to_owned()));
    }

    // Its own task, because stopping the nano halfway would otherwise lose the new tokens...
    task::spawn(refresh(connection_id)).await?
}

async fn refresh(connection_id: u64) -> laravel::Result<Result<String, Refusal>> {
    let _changing = CHANGING.lock().await;

    // Someone else may have refreshed it while this one waited...
    let Some(account) = load(connection_id).await? else {
        return Ok(Err(Refusal::key(ENDED)));
    };

    if let Some(token) = account.fresh_token() {
        return Ok(Ok(token.to_owned()));
    }

    let (account, still_works) = match account.refresh().await {
        Ok(account) => (account, true),
        Err(NotRefreshed::Ended) => (account.signed_out(), false),
        Err(NotRefreshed::Unavailable) => {
            return Ok(account
                .usable_token()
                .map(str::to_owned)
                .ok_or_else(|| Refusal::key("Nanocrew couldn't renew your ChatGPT sign-in. Try again in a minute.")));
        }
    };

    ModelConnection::query()
        .filter(ModelConnection::id.eq(connection_id))
        .update()
        .encrypted_key(Some(seal(&account)?))
        .checked(still_works)
        .await?;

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
    // Its own task, because closing the tab halfway would otherwise lose the account...
    task::spawn(connect(user, attempt, callback)).await?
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

    let access = Access {
        provider: Provider::ChatGpt,
        address: None,
        key: account.usable_token().map(str::to_owned),
        account: Some(account),
    };
    let connected = match access.connect().await {
        Ok(connected) => connected,
        Err(refusal) => return Ok(Err(Refusal::address(refusal.message))),
    };

    let Some(connection_id) = connection_id else {
        return models::save(&user, connected).await.map(Ok);
    };

    let _changing = CHANGING.lock().await;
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
    let _changing = CHANGING.lock().await;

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
