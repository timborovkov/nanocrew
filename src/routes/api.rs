use laravel::http::middleware::{LimitBody, LimitUploads};
use laravel::prelude::*;
use serde_json::json;

use crate::actions::call_settings;
use crate::actions::telegram::bots;
use crate::http::handlers::{github_deliveries, phone_calls, teams, telegram, webhooks, whatsapp};

pub fn routes(route: &mut Router) {
    route.get("/version", async || Json(json!({ "laravel": laravel::VERSION })));

    // The path without the `/api` that every route here gets...
    route
        .post(bots::WEBHOOK_ROUTE, telegram::store)
        .middleware(LimitBody::bytes(telegram::MAX_BODY_BYTES))
        .middleware(LimitUploads::bytes(telegram::MAX_BODY_BYTES));

    route.get(call_settings::LINE, phone_calls::line);

    route.get(whatsapp::ROUTE, whatsapp::show);
    route
        .post(whatsapp::ROUTE, whatsapp::store)
        .middleware(LimitBody::bytes(whatsapp::MAX_BODY_BYTES))
        .middleware(LimitUploads::bytes(whatsapp::MAX_BODY_BYTES));

    route
        .post(teams::ROUTE, teams::store)
        .middleware(LimitBody::bytes(teams::MAX_BODY_BYTES))
        .middleware(LimitUploads::bytes(teams::MAX_BODY_BYTES));

    route
        .post("/webhooks/{webhook}", webhooks::store)
        .middleware(LimitBody::bytes(webhooks::MAX_BODY_BYTES))
        .middleware(LimitUploads::bytes(webhooks::MAX_BODY_BYTES));

    route
        .post("/github/{github}", github_deliveries::store)
        .middleware(LimitBody::bytes(github_deliveries::MAX_BODY_BYTES))
        .middleware(LimitUploads::bytes(github_deliveries::MAX_BODY_BYTES));
}
