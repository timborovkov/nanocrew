use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;

use crate::actions::spaces::{self, NewAccount};
use crate::actions::{invites, members, sso};
use crate::http::handlers::{invites as opened, nanos};
use crate::models::User;

/// Like `SignUp`, but it only says whether an email address is taken to someone with an invite.
#[laravel::input]
#[validate(anyone)]
pub struct InvitedSignUp {
    #[validate(required, max_length(255))]
    pub name: String,
    #[transform(lowercase)]
    #[validate(required, email, max_length(255))]
    pub email: String,
    #[validate(required, password, confirmed)]
    pub password: Password,
}

/// Make an account for whoever has an invite, also while sign-up is closed. It's good for one account.
pub async fn store(auth: Auth<User>, session: Session, Valid(form): Valid<InvitedSignUp>) -> laravel::Result<Redirect> {
    let Some(token_hash) = opened::opened(&session) else {
        return Ok(redirect!(opened::show));
    };

    if let Some(sso) = sso::required().await? {
        invalid!(email => format!("Join with {} instead.", sso.name));
    }

    let joined = laravel::db::transaction(async |_tx| {
        // First, and undone with the rest if something below doesn't work out...
        let Some(space_id) = invites::claim(&token_hash).await? else {
            return Ok(None);
        };

        if User::query().filter(User::email.eq(&form.email)).exists().await? {
            invalid!(email => "There's an account with this email already. Log in instead.");
        }

        let user = spaces::create_account(NewAccount {
            name: &form.name,
            email: &form.email,
            password: &form.password,
        })
        .await?;
        members::add(&user, space_id).await?;

        Ok(Some((user, space_id)))
    })
    .await?;

    let Some((user, space_id)) = joined else {
        return Ok(redirect!(opened::show));
    };

    opened::forget(&session);
    auth.login(&user).remember(true).await?;
    members::announce(&user, space_id).await?;

    Ok(redirect!(nanos::index))
}
