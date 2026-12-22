use laravel::http::middleware::{LimitBody, LimitUploads, Throttle};
use laravel::prelude::*;
use serde_json::json;

use crate::http::handlers::webhooks;

pub fn routes(route: &mut Router) {
    route.get("/version", async || Json(json!({ "laravel": laravel::VERSION })));

    route
        .post("/webhooks/{webhook}", webhooks::store)
        .middleware(Throttle::per_minute(60).bucket("webhooks"))
        .middleware(LimitBody::bytes(webhooks::MAX_BODY_BYTES))
        .middleware(LimitUploads::bytes(webhooks::MAX_BODY_BYTES));
}
