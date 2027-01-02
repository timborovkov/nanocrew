use laravel::prelude::*;
use laravel::session::Session;

use crate::actions::audit;
use crate::actions::devices::Login;
use crate::actions::page_nanos;
use crate::models::{Did, Nano, NanoRole, Page, PagePolicy, User};

#[laravel::input]
#[validate(authorize(PagePolicy::manage, route))]
pub struct EditPageNano {
    pub role: NanoRole,
}

/// Decide what another nano of the space may do with an artifact.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    page: Page,
    Params((_, nano_id)): Params<(u64, u64)>,
    session: Session,
    Valid(input): Valid<EditPageNano>,
) -> laravel::Result<Redirect> {
    let maker = Nano::find_or_fail(page.nano_id).await?;
    let nano = Nano::find(nano_id)
        .await?
        .filter(|nano| nano.space_id == maker.space_id && nano.id != maker.id)
        .ok_or_else(|| laravel::abort(404))?;

    page_nanos::give(&page, &nano, &Login::of(&session), input.role).await?;

    audit::by(&user, Did::ArtifactOpened)
        .about_page(&page)
        .await?
        .detail(audit::nano_role(input.role))
        .save()
        .await?;

    Ok(Redirect::back())
}
