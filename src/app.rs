use laravel::foundation::ApplicationBuilder;
use laravel::prelude::*;
use laravel::{Application, inertia, model};

use crate::actions::uploads;
use crate::http::middleware::HandleInertiaRequests;
use crate::models::User;
use crate::routes;
use crate::services::addresses;
use crate::services::runner::Runner;

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(migrations())
        .with_schema(laravel::db::schema!("database/schema"))
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_services(|app| {
            app.instance(addresses::client());
        })
        // A provider's key has no business in the session. People paste them into the address too...
        .with_errors(|errors, _| {
            errors.dont_flash(["key", "address"]);
        })
        .with_ticks(|ticks, _| {
            ticks
                .every(30.seconds(), recover_runs)
                .name("recover-runs")
                .immediately()
                .when(|host| host.is_server());
            ticks
                .every(1.hour(), uploads::sweep)
                .name("sweep-uploads")
                .when(|host| host.is_server());
        })
        .with_routing(|routing, _| {
            routing
                .web(routes::web::routes)
                .api(routes::api::routes)
                .channels(routes::channels::routes)
                .health("/up");
        })
        .with_middleware(|middleware, _| {
            middleware.web(|web| {
                web.append(inertia::middleware(HandleInertiaRequests));
            });
        })
}

async fn recover_runs(runner: Inject<Runner>) -> laravel::Result<()> {
    runner.recover().await
}

pub fn create() -> Application {
    configure().create()
}
