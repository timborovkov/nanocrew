use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::invalid;

use crate::actions::audit;
use crate::actions::devices::Login;
use crate::actions::members;
use crate::http::handlers::nanos;
use crate::models::{About, Did, SpaceMember, SpaceMemberPolicy, User};

/// Make someone an owner too.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    member: SpaceMember,
    session: Session,
) -> laravel::Result<Redirect> {
    user.authorize(SpaceMemberPolicy::own, &member).await?;

    members::make_owner(&member, &Login::of(&session)).await?;

    audit::by(&user, Did::OwnerMade)
        .in_space(member.space_id)
        .about(About::User, member.user_id)
        .save()
        .await?;

    Ok(Redirect::back())
}

/// Take someone out, or leave.
pub async fn destroy(Authenticated(user): Authenticated<User>, member: SpaceMember) -> laravel::Result<Redirect> {
    user.authorize(SpaceMemberPolicy::remove, &member).await?;

    if !members::remove(&member, &user).await? {
        invalid!("member" => "Make someone else an owner first, or delete the space.");
    }

    Ok(if member.user_id == user.id {
        redirect!(nanos::index)
    } else {
        Redirect::back()
    })
}
