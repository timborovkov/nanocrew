use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::prelude::*;

use crate::http::handlers::{
    approvals, archives, feed, memories, messages, nanos, registrations, sessions, settings, shared_memories, stops,
};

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
        route.delete("/nanos/{nano}", nanos::destroy);

        route.post("/nanos/{nano}/messages", messages::store);
        route.post("/nanos/{nano}/approvals", approvals::store);
        route.post("/nanos/{nano}/stop", stops::store);

        route.post("/nanos/{nano}/archive", archives::store);
        route.delete("/nanos/{nano}/archive", archives::destroy);
        route.post("/nanos/{nano}/memories", memories::store);
        route.patch("/memories/{memory}", memories::update);
        route.delete("/memories/{memory}", memories::destroy);

        route.get("/settings", settings::index);
        route.get("/settings/appearance", settings::appearance);
        route.get("/settings/memory", shared_memories::index);
        route.post("/settings/memory", shared_memories::store);
    });

    // Answers guests itself, so logging in never lands someone on a stream...
    route.get("/feed", feed::show);

    route.fallback(async || laravel::abort(404));
}
