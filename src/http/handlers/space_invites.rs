use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::session::Session;
use laravel::validation::invalid;
use serde_json::{Value, json};

use crate::actions::audit;
use crate::actions::devices::Login;
use crate::actions::invites;
use crate::http::handlers::invites as invited;
use crate::models::{Did, Space, SpaceInvite, SpaceInvitePolicy, SpacePolicy, User};

/// How many invites one person can have sent by email in a day.
const EMAILS_A_DAY: u32 = 20;

#[laravel::input]
#[validate(authorize(SpacePolicy::own, route))]
pub struct NewInvite {
    /// Where to send it, if email is set up.
    #[validate(email, max_length(255))]
    pub email: Option<String>,
}

/// Make a link that lets one person in.
///
/// It's in this answer and nowhere else. A redirect would have to leave it in the session.
pub async fn store(
    Authenticated(user): Authenticated<User>,
    space: Space,
    session: Session,
    Valid(input): Valid<NewInvite>,
) -> laravel::Result<Json<Value>> {
    if input.email.is_some() && !invites::can_send() {
        invalid!("email" => "This server can't send email yet.");
    }

    // Anyone can sign up on some servers, and none of them should send much mail to strangers...
    if input.email.is_some()
        && rate_limit::attempt(&format!("invite-emails:{}", user.id), Limit::per_day(EMAILS_A_DAY))
            .await?
            .is_err()
    {
        invalid!("email" => "That’s enough emails for today. You can still create a link and send it yourself.");
    }

    let Some((id, token)) = invites::invite(&space, &Login::of(&session), &user, input.email.clone()).await? else {
        invalid!("email" => "There are 20 open invites already. Cancel one first.");
    };

    // After the #, so it never reaches a server's log, or another site as the page people came from...
    let link = format!("{}#{token}", route!(invited::show)?);
    let sent = match &input.email {
        Some(email) => invites::send(&space, &user, email, link.clone()).await,
        None => false,
    };

    audit::by(&user, Did::InviteMade).in_space(space.id).save().await?;

    Ok(Json(json!({ "id": id, "link": link, "sent": sent })))
}

pub async fn destroy(Authenticated(user): Authenticated<User>, invite: SpaceInvite) -> laravel::Result<Redirect> {
    user.authorize(SpaceInvitePolicy::own, &invite).await?;

    let space_id = invite.space_id;
    invites::cancel(invite).await?;

    audit::by(&user, Did::InviteCancelled).in_space(space_id).save().await?;

    Ok(Redirect::back())
}
