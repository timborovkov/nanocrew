use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::prelude::*;

use crate::http::handlers::{approvals, messages, nanos, registrations, sessions};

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
        route.post("/nanos", nanos::store);
        route.get("/nanos/{nano}", nanos::show);
        route.put("/nanos/{nano}", nanos::update);
        route.delete("/nanos/{nano}", nanos::destroy);

        route.post("/nanos/{nano}/messages", messages::store);
        route.post("/nanos/{nano}/approvals", approvals::store);
    });

    route.fallback(async || laravel::abort(404));
}
