use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::actions::{approval_queue, connections};
use crate::models::User;

/// Everything that waits for whoever is looking. The cards are answered through `approvals`.
pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    Ok(inertia::render(
        "Approvals/Index",
        props! {
            approvals => approval_queue::load(&user).await?,
            services => connections::labels(&user).await?,
        },
    ))
}
