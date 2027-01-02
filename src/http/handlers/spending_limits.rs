use laravel::prelude::*;
use laravel::session::Session;

use crate::actions::audit;
use crate::actions::devices::Login;
use crate::actions::spending;
use crate::models::{Did, User};

#[laravel::input]
#[validate(authenticated)]
pub struct ChosenLimit {
    /// In dollars for each month. Without one there's no limit.
    #[validate(between(0.01, 1000000.0))]
    pub limit: Option<f64>,
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    session: Session,
    Valid(input): Valid<ChosenLimit>,
) -> laravel::Result<Redirect> {
    spending::limit(&user, &Login::of(&session), input.limit).await?;

    audit::by(&user, Did::LimitChanged).save().await?;

    Ok(Redirect::back())
}
