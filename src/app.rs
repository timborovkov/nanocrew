use laravel::config::Section;
use laravel::cookie::EncryptCookies;
use laravel::foundation::ApplicationBuilder;
use laravel::http::middleware::TrimStrings;
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use laravel::{Application, inertia, model, task};
use serde_json::json;

use crate::actions::audit;
use crate::actions::chat_apps;
use crate::actions::devices;
use crate::actions::mail;
use crate::actions::telegram::{inbox, outbox};
use crate::actions::{
    awaited_commands, backup_schedules, bringing, coding_sessions, coding_steps, expiries, github_deliveries, goals,
    guests, lists, meetings, members, nanos, own_commands, phone_calls, places, pull_requests, push, quiet_chats,
    routine_runs, spending, subagents, tasks, telemetry, tidying, uploads, usage,
};
use crate::config::services::{Proxies, RailwayConfig, Sentry, TrustedProxies};
use crate::http::middleware::{
    HandleInertiaRequests, compress_text, encrypt_history, guard_shared_pages, keep_built_files, keep_new_cookies,
    know_device, leave_out_known_parts, limit_permissions, refuse_nanos_browser,
};
use crate::models::User;
use crate::routes;
use crate::services::addresses;
use crate::services::error_reports::ErrorReports;
use crate::services::providers;
use crate::services::runner::Runner;
use crate::services::sandbox::Sandbox;
use crate::services::search::built_in;

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    let error_reports = ErrorReports::default();
    let reporter = error_reports.clone();

    Application::configure()
        .with_migrations(migrations())
        .with_schema(laravel::db::schema!("database/schema"))
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_services(move |app| {
            app.instance(providers::patient(addresses::client()));
            app.instance(error_reports);
        })
        // A provider's key or a payment card has no business in the session. People paste keys into the
        // address too...
        .with_errors(move |errors, config| {
            // Finding out who called whom takes a while, so only when someone gets to see it...
            errors.capture_backtraces(
                config
                    .section::<Sentry>()
                    .dsn
                    .as_deref()
                    .is_some_and(|dsn| !dsn.is_empty()),
            );
            errors.report_all(move |error| reporter.take(error));
            errors.dont_flash(["key", "address", "secret", "client_secret", "token", "auth", "password"]);
            errors.dont_flash(["number", "expiry", "holder", "security_code"]);

            // Otherwise a refusal waits in the session for the next page load, which can be another
            // tab's, and the save looks like it worked. `lib/refusals.ts` reads the answer...
            errors.render(|error: &InvalidInput, request, status| {
                let refused = request.header("X-Inertia").is_some() && status == 422;

                refused.then(|| (status, Json(json!({ "errors": error }))).into_response())
            });
        })
        .with_ticks(|ticks, _| {
            ticks
                .every(30.seconds(), recover_runs)
                .name("recover-runs")
                .immediately()
                .when(|host| host.is_server());
            ticks
                .every(1.minute(), usage::price_new)
                .name("price-usage")
                .when(|host| host.is_server());
            ticks
                .every(1.hour(), telemetry::report_due)
                .name("report-usage")
                .immediately()
                .when(|host| host.is_server());
            ticks
                .every(1.minute(), spending::tell_reached)
                .name("tell-reached-limits")
                .when(|host| host.is_server());
            ticks
                .every(15.seconds(), routine_runs::start_due)
                .name("start-due-routines")
                .immediately()
                .when(|host| host.is_server());
            ticks
                .every(1.minute(), quiet_chats::look_back_due)
                .name("look-back-at-chats")
                .when(|host| host.is_server());
            ticks
                .every(1.minute(), tidy_memories)
                .name("tidy-memories")
                .when(|host| host.is_server());
            ticks
                .every(1.hour(), tidying::forget_old)
                .name("forget-old-tidyings")
                .immediately()
                .when(|host| host.is_server());
            ticks
                .every(15.seconds(), goals::go_on_due)
                .name("go-on-with-goals")
                .immediately()
                .when(|host| host.is_server());
            ticks
                .every(10.seconds(), meetings::follow)
                .name("follow-meetings")
                .when(|host| host.is_server());
            ticks
                .every(20.seconds(), awaited_commands::follow)
                .name("follow-commands")
                .when(|host| host.is_server());
            ticks
                .every(20.seconds(), coding_sessions::follow)
                .name("follow-coding")
                .when(|host| host.is_server());
            ticks
                .every(5.seconds(), coding_steps::follow)
                .name("read-steps-of-coding-agents")
                .when(|host| host.is_server());
            ticks
                .every(15.seconds(), pull_requests::follow)
                .name("follow-pull-requests")
                .when(|host| host.is_server());
            ticks
                .every(5.seconds(), phone_calls::follow)
                .name("follow-calls")
                .when(|host| host.is_server());
            ticks
                .every(15.seconds(), github_deliveries::start_waiting)
                .name("start-waiting-events")
                .immediately()
                .when(|host| host.is_server());
            ticks
                .every(1.minute(), routine_runs::expire_approvals)
                .name("expire-approvals")
                .immediately()
                .when(|host| host.is_server());
            ticks
                .every(1.hour(), uploads::sweep)
                .name("sweep-uploads")
                .when(|host| host.is_server());
            ticks
                .every(1.second(), inbox::ask)
                .name("ask-telegram")
                .when(|host| host.is_server());
            ticks
                .every(1.second(), inbox::handle)
                .name("handle-telegram")
                .when(|host| host.is_server());
            ticks
                .every(1.second(), inbox::fetch)
                .name("fetch-telegram")
                .when(|host| host.is_server());
            ticks
                .every(1.second(), outbox::send)
                .name("send-telegram")
                .when(|host| host.is_server());
            ticks
                .every(1.second(), outbox::send_files)
                .name("send-telegram-files")
                .when(|host| host.is_server());
            ticks
                .every(1.hour(), inbox::sweep)
                .name("sweep-telegram")
                .immediately()
                .when(|host| host.is_server());
            ticks
                .every(1.second(), chat_apps::line::keep_open)
                .name("listen-to-chat-apps")
                .when(|host| host.is_server());
            ticks
                .every(10.seconds(), chat_apps::texts::read)
                .name("read-texts")
                .when(|host| host.is_server());
            ticks
                .every(1.second(), chat_apps::inbox::handle)
                .name("handle-chat-apps")
                .when(|host| host.is_server());
            ticks
                .every(1.second(), chat_apps::inbox::fetch)
                .name("fetch-chat-apps")
                .when(|host| host.is_server());
            ticks
                .every(1.second(), chat_apps::outbox::send)
                .name("send-chat-apps")
                .when(|host| host.is_server());
            ticks
                .every(1.second(), chat_apps::outbox::send_files)
                .name("send-chat-app-files")
                .when(|host| host.is_server());
            ticks
                .every(1.hour(), chat_apps::inbox::sweep)
                .name("sweep-chat-apps")
                .immediately()
                .when(|host| host.is_server());
            ticks
                .every(10.seconds(), mail::inbox::read)
                .name("read-mail")
                .when(|host| host.is_server());
            ticks
                .every(3.seconds(), mail::outbox::send)
                .name("send-mail")
                .when(|host| host.is_server());
            ticks
                .every(1.hour(), mail::inbox::sweep)
                .name("sweep-mail")
                .immediately()
                .when(|host| host.is_server());
            ticks
                .every(1.second(), push::deliver)
                .name("send-notifications")
                .when(|host| host.is_server());
            ticks
                .every(10.minutes(), nanos::remove_leftover_computers)
                .name("remove-leftover-computers")
                .when(|host| host.is_server());
            ticks
                .every(1.minute(), members::clear_deleted)
                .name("clear-deleted-spaces")
                .immediately()
                .when(|host| host.is_server());
            ticks
                .every(1.day(), lists::forget_deleted)
                .name("forget-deleted-records")
                .immediately()
                .when(|host| host.is_server());
            ticks
                .every(1.day(), audit::forget_old)
                .name("forget-old-audit-entries")
                .immediately()
                .when(|host| host.is_server());
            ticks
                .every(1.day(), guests::forget_old)
                .name("forget-old-guests")
                .immediately()
                .when(|host| host.is_server());
            ticks
                .every(1.day(), own_commands::forget_old)
                .name("forget-old-commands")
                .immediately()
                .when(|host| host.is_server());
            ticks
                .every(1.day(), tasks::forget_deleted)
                .name("forget-deleted-tasks")
                .immediately()
                .when(|host| host.is_server());
            ticks
                .every(1.day(), subagents::forget_old_steps)
                .name("forget-steps-of-subagents")
                .immediately()
                .when(|host| host.is_server());
            ticks
                .every(1.day(), coding_steps::forget_old)
                .name("forget-steps-of-coding-agents")
                .immediately()
                .when(|host| host.is_server());
            ticks
                .every(3.seconds(), places::follow_setups)
                .name("follow-place-setups")
                .immediately()
                .when(|host| host.is_server());
            ticks
                .every(1.minute(), prepare_computers)
                .name("prepare-computers")
                .immediately()
                .when(|host| host.is_server());
            ticks
                .every(10.minutes(), bringing::clear_cut_off)
                .name("clear-files-cut-off")
                .when(|host| host.is_server());
            ticks
                .every(1.minute(), built_in::stop_when_idle)
                .name("stop-idle-search")
                .when(|host| host.is_server());
            ticks
                .every(1.hour(), expiries::look)
                .name("look-at-keys")
                .immediately()
                .when(|host| host.is_server());
            ticks
                .every(30.seconds(), backup_schedules::start_due)
                .name("start-due-backups")
                .immediately()
                .when(|host| host.is_server());
        })
        .with_routing(|routing, _| {
            routing.web(routes::web::routes).api(routes::api::routes).health("/up");
        })
        .with_middleware(|middleware, config| {
            let TrustedProxies(proxies) = &config.section::<Proxies>().trusted;

            if !proxies.is_empty() {
                middleware.trust_proxies(proxies);
            }

            // "report " and "report" are two files, and deleting one mustn't delete the other...
            // And what someone made of a mail goes out just as they left it...
            // So is a key under which an artifact saved something...
            middleware.replace(TrimStrings::except([
                "path",
                "folder",
                "file",
                "edits.*.text",
                "changes.*.key",
            ]));

            // Signing in with ChatGPT comes back to this one, whatever people opened...
            if host_of(&config.app.url) == "localhost" {
                middleware.trust_hosts(["localhost", "*.localhost", "127.0.0.1"]);
            }

            middleware.replace(EncryptCookies::except([devices::COOKIE]));
            middleware.append(compress_text);
            middleware.append(keep_built_files);
            middleware.web(|web| {
                web.prepend(keep_new_cookies);
                web.prepend(refuse_nanos_browser);
                web.append(limit_permissions);
                web.append(guard_shared_pages);
                web.append(know_device);
                web.append(leave_out_known_parts);
                web.append(inertia::middleware(HandleInertiaRequests));
                web.append(encrypt_history);
            });
        })
}

async fn recover_runs(runner: Inject<Runner>) -> laravel::Result<()> {
    runner.recover().await
}

/// On its own, because the server would wait for a tick when it stops.
async fn prepare_computers(sandbox: Inject<Sandbox>, config: Section<RailwayConfig>) {
    task::spawn(async move { sandbox.prepare(config.prepared_disks).await });
}

/// On its own too. One that's cut off changed nothing, and isn't asked for again that night.
async fn tidy_memories() {
    task::spawn(async {
        if let Err(error) = tidying::tidy_next().await {
            laravel::report(error);
        }
    });
}

pub fn create() -> Application {
    configure().create()
}

pub fn host_of(url: &str) -> &str {
    let host = url.split_once("://").map_or(url, |(_, rest)| rest);

    host.split([':', '/']).next().unwrap_or_default()
}
