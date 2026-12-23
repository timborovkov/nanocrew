use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;

use crate::actions::{approvals, models};
use crate::models::{ApprovalMode, User};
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
    feed: Inject<Feed>,
    Valid(input): Valid<ChosenMode>,
) -> laravel::Result<Redirect> {
    update!(user {
        approval_mode: input.mode
    })
    .await?;
    feed.person_changed(&user);

    Ok(redirect!(index))
}
