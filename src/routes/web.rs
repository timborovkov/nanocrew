use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::http::middleware::{LimitUploads, Timeout};
use laravel::prelude::*;

use crate::http::handlers::{
    approval_rules, approval_settings, approvals, archives, chatgpt_sign_ins, computer_places, computers,
    connection_tests, feed, files, images, memories, messages, model_choices, model_connections, nanos, old_files,
    place_computers, place_files, place_keys, place_tests, registrations, routine_runs, routine_webhooks, routines,
    screenshots, sessions, settings, shared_memories, stops, timezones, uploads, usage, vouches,
};
use crate::services::chatgpt::CALLBACK_PATH;

pub fn routes(route: &mut Router) {
    route.middleware(RedirectIfAuthenticated).group(|route| {
        route.get("/login", sessions::create);
        route.post("/login", sessions::store);
        route.get("/register", registrations::create);
        route.post("/register", registrations::store);
    });

    route.middleware(Authenticate).group(|route| {
        route.post("/logout", sessions::destroy);

        route.get("/", nanos::index);
        route.get("/nanos/new", nanos::create);
        route.post("/nanos", nanos::store);
        route.get("/nanos/{nano}", nanos::show);
        route.patch("/nanos/{nano}", nanos::update);
        // Removing a container and its files can be slow...
        route
            .delete("/nanos/{nano}", nanos::destroy)
            .middleware(Timeout::after(2.minutes()));

        route
            .post("/nanos/{nano}/messages", messages::store)
            .middleware(LimitUploads::megabytes(messages::MAX_REQUEST_MEGABYTES));
        route.get("/nanos/{nano}/uploads/{upload}", uploads::show);
        route.post("/nanos/{nano}/approvals", approvals::store);
        route.post("/nanos/{nano}/stop", stops::store);
        route.put("/nanos/{nano}/model", model_choices::nano);

        // The first start may have to download the image...
        route
            .put("/nanos/{nano}/computer", computers::update)
            .middleware(Timeout::after(5.minutes()));
        route
            .delete("/nanos/{nano}/computer", computers::destroy)
            .middleware(Timeout::after(2.minutes()));
        route.post("/nanos/{nano}/computer/files", old_files::store);
        route.get("/nanos/{nano}/files", files::show);
        route
            .post("/nanos/{nano}/files", files::store)
            .middleware(LimitUploads::megabytes(26))
            .middleware(Timeout::after(2.minutes()));
        route
            .delete("/nanos/{nano}/files", files::destroy)
            .middleware(Timeout::after(2.minutes()));
        route.get("/nanos/{nano}/files/image", images::show);
        route.get("/nanos/{nano}/screenshots/{screenshot}", screenshots::show);
        route.post("/nanos/{nano}/archive", archives::store);
        route.delete("/nanos/{nano}/archive", archives::destroy);
        route.post("/nanos/{nano}/memories", memories::store);
        route.patch("/memories/{memory}", memories::update);
        route.delete("/memories/{memory}", memories::destroy);

        route.post("/nanos/{nano}/routines", routines::store);
        route.patch("/routines/{routine}", routines::update);
        route.delete("/routines/{routine}", routines::destroy);
        route.post("/routines/{routine}/run", routine_runs::store);
        route.delete("/routines/{routine}/run", routine_runs::destroy);
        route.post("/routines/{routine}/vouch", vouches::store);
        route.post("/routines/{routine}/webhook", routine_webhooks::store);
        route.delete("/routines/{routine}/webhook", routine_webhooks::destroy);

        route.get("/settings", settings::index);
        route.get("/settings/appearance", settings::appearance);
        route.get("/settings/memory", shared_memories::index);
        route.post("/settings/memory", shared_memories::store);
        route.get("/settings/usage", usage::index);
        route.get("/settings/models", model_connections::index);
        route.post("/settings/models", model_connections::store);
        route.get("/settings/chatgpt/sign-in", chatgpt_sign_ins::create);
        route.post("/settings/chatgpt/sign-in", chatgpt_sign_ins::store);
        route.put("/settings/models/{model_connection}", model_connections::update);
        route.delete("/settings/models/{model_connection}", model_connections::destroy);
        route.post("/settings/models/{model_connection}/test", connection_tests::store);
        route.put("/settings/main-model", model_choices::main);
        route.get("/settings/computers", computer_places::index);
        // Every nano's computer is stopped first...
        route
            .put("/settings/computers", computer_places::update)
            .middleware(Timeout::after(2.minutes()));
        route.put("/settings/computers/{place}/key", place_keys::update);
        route.delete("/settings/computers/{place}/key", place_keys::destroy);
        // A new machine may have to download the image...
        route
            .post("/settings/computers/{place}/test", place_tests::store)
            .middleware(Timeout::after(6.minutes()));
        route
            .delete("/settings/computers/{place}", place_computers::destroy)
            .middleware(Timeout::after(5.minutes()));
        route.post("/settings/computers/{place}/files", place_files::store);
        route.get("/settings/timezone", timezones::show);
        route.put("/settings/timezone", timezones::update);
        route.get("/settings/approvals", approval_settings::index);
        route.put("/settings/approvals", approval_settings::update);
        route.put("/settings/approval-model", model_choices::approvals);
        route.post("/settings/approval-rules", approval_rules::store);
        route.patch("/settings/approval-rules/{approval_rule}", approval_rules::update);
        route.delete("/settings/approval-rules/{approval_rule}", approval_rules::destroy);
    });

    // OpenAI comes back to 127.0.0.1, where someone who uses localhost isn't logged in...
    route.get(CALLBACK_PATH, chatgpt_sign_ins::show);

    // Answers guests itself, so logging in never lands someone on a stream...
    route.get("/feed", feed::show);

    route.fallback(async || laravel::abort(404));
}
