use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;
use laravel::session::Session;

use crate::actions::devices::Login;
use crate::actions::{approvals, audit, models};
use crate::models::{ApprovalMode, Did, User};
use crate::services::approvals::tools;
use crate::services::feed::Feed;

#[laravel::input]
#[validate(authenticated)]
pub struct ChosenMode {
    pub mode: ApprovalMode,
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let user_id = user.id;

    Ok(inertia::render(
        "Settings/Approvals",
        props! {
            accountApprovalMode => user.approval_mode,
            approvalModel => models::approval_model(&user).await?,
            approvalRules => approvals::rules(&user).await?,
            approvalTools => tools(),
            modelGroups => inertia::optional(async move || models::groups(user_id).await),
        },
    ))
}

pub async fn update(
    Authenticated(mut user): Authenticated<User>,
    session: Session,
    feed: Inject<Feed>,
    Valid(input): Valid<ChosenMode>,
) -> laravel::Result<Redirect> {
    Login::of(&session)
        .transaction(async || {
            update!(user {
                approval_mode: input.mode
            })
            .await
        })
        .await?;
    feed.person_changed(&user);

    audit::by(&user, Did::ModeChanged)
        .detail(audit::mode(Some(input.mode)))
        .save()
        .await?;

    Ok(redirect!(index))
}
