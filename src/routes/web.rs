use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::http::middleware::LimitUploads;
use laravel::prelude::*;

use crate::http::handlers::{approvals, feed, messages, nanos, registrations, sessions, settings, stops, uploads};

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
        route.put("/nanos/{nano}", nanos::update);
        route.delete("/nanos/{nano}", nanos::destroy);

        route
            .post("/nanos/{nano}/messages", messages::store)
            .middleware(LimitUploads::megabytes(messages::MAX_REQUEST_MEGABYTES));
        route.get("/nanos/{nano}/uploads/{upload}", uploads::show);
        route.post("/nanos/{nano}/approvals", approvals::store);
        route.post("/nanos/{nano}/stop", stops::store);

        route.get("/settings", settings::index);
        route.get("/settings/appearance", settings::appearance);
    });

    // Answers guests itself, so logging in never lands someone on a stream...
    route.get("/feed", feed::show);

    route.fallback(async || laravel::abort(404));
}
