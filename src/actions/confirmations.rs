//! Whether someone showed a moment ago that it's them, for what being logged in isn't enough for.

use laravel::cache;
use laravel::cookie::Cookie;
use laravel::http::Request;
use laravel::session::Session;
use laravel::time::{Span, ToSpan};
use laravel::validation::invalid;

use crate::actions::devices::Login;
use crate::actions::invites::hash;
use crate::models::User;

const SECRET_CHARS: usize = 40;

/// What they showed it for. It counts for nothing else.
#[derive(Debug, Clone, Copy)]
pub enum Purpose<'a> {
    /// Changing how they log in, and where.
    Login,
    /// Downloading the backup with this name.
    Download(&'a str),
    /// Paying at a site for the first time.
    Pay,
}

impl Purpose<'_> {
    /// Only the browser that showed it gets this. Whoever copied its cookies before is in the same
    /// session, and could wait there for its owner to show who they are.
    const fn cookie(self) -> &'static str {
        match self {
            Self::Login => "confirmed",
            Self::Download(_) => "confirmed_download",
            Self::Pay => "confirmed_payment",
        }
    }

    fn lasts(self) -> Span {
        match self {
            Self::Login => 10.minutes(),
            // Long enough to go on with a download that broke off...
            Self::Download(_) | Self::Pay => 5.minutes(),
        }
    }

    // In the cache, because a page that loads at the same time saves the session as it was before...
    fn key(self, user: &User, secret: &str) -> String {
        let (id, secret) = (user.id, hash(secret));

        match self {
            Self::Login => format!("confirmed:{id}:{secret}"),
            Self::Download(name) => format!("confirmed-download:{id}:{secret}:{}", hash(name)),
            Self::Pay => format!("confirmed-payment:{id}:{secret}"),
        }
    }
}

/// It counts for this browser and session only, and ends with it. The answer has to carry the cookie.
pub async fn give(user: &User, session: &Session, purpose: Purpose<'_>) -> laravel::Result<Cookie> {
    Login::of(session).ensure().await?;

    let secret = laravel::str::random(SECRET_CHARS);
    cache::put(&purpose.key(user, &secret), hash(&session.id()), purpose.lasts()).await?;

    Ok(Cookie::new(purpose.cookie(), secret).max_age(purpose.lasts()))
}

/// What a request brought to show it. Whatever needs it is saved in a transaction of this, which looks
/// again: a request can take long, and what counted when it began may have ended.
#[derive(Debug, Clone)]
pub struct Confirmation {
    login: Login,
    key: Option<String>,
    session: String,
}

impl Confirmation {
    pub fn of(user: &User, session: &Session, request: &Request, purpose: Purpose<'_>) -> Self {
        Self {
            login: Login::of(session),
            key: request
                .cookie(purpose.cookie())
                .map(|secret| purpose.key(user, &secret)),
            session: hash(&session.id()),
        }
    }

    pub async fn counts(&self) -> laravel::Result<bool> {
        let Some(key) = &self.key else {
            return Ok(false);
        };
        let given = cache::get::<String>(key).await?;

        Ok(given.is_some_and(|given| given == self.session))
    }

    /// Refuse to go on until they showed it. The page asks them once it sees this.
    pub async fn ensure(&self) -> laravel::Result<()> {
        if self.counts().await? {
            return Ok(());
        }

        invalid!(confirm => "Show that it’s you first.");
    }

    /// Save something, only if both the login and this still count.
    pub async fn transaction<T>(&self, save: impl AsyncFnOnce() -> laravel::Result<T>) -> laravel::Result<T> {
        self.login
            .transaction(async || {
                self.ensure().await?;
                save().await
            })
            .await
    }

    pub async fn end(&self) -> laravel::Result<()> {
        if let Some(key) = &self.key {
            cache::forget(key).await?;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use laravel::testing::prelude::*;

    use super::*;

    /// Looked at once more in there, because it can end after a handler looked.
    #[laravel::test(app = crate::testing::create)]
    async fn nothing_is_saved_once_the_login_or_the_confirmation_ended(_app: Application) -> laravel::Result<()> {
        cache::put("the-key", "session", 1.minute()).await?;
        let confirmation = |login, key: &str| Confirmation {
            login,
            key: Some(key.to_owned()),
            session: "session".to_owned(),
        };
        let (here, gone) = (crate::testing::login(), crate::testing::ended_login());

        for (confirmation, saves) in [
            (confirmation(here.clone(), "the-key"), true),
            (confirmation(gone, "the-key"), false),
            (confirmation(here, "another-key"), false),
        ] {
            let mut saved = false;
            let result = confirmation
                .transaction(async || {
                    saved = true;
                    Ok(())
                })
                .await;

            assert_eq!((saved, result.is_ok()), (saves, saves));
        }

        Ok(())
    }
}
