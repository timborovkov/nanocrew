use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::http::middleware::{LimitBody, LimitUploads, PreventRequestForgery, Throttle, Timeout};
use laravel::prelude::*;
use laravel::session::StartSession;

use crate::actions::{managed_apps as managed, sign_ins, sso};
use crate::http::handlers::{
    answers, apis, app_icons, app_manifests, approval_queue, approval_rules, approval_settings, approvals, archives,
    artifact_comments, artifact_data, artifact_messages, artifact_problems, artifact_settings, backup_downloads,
    backups, call_settings, chat_accounts, chat_apps, chat_reads, chatgpt_sign_ins, coding_computers, coding_stops,
    coding_terminals, coding_workplaces, comment_requests, computer_places, computers, confirmations,
    connection_checks, connection_sign_ins, connection_tests, connection_tools, connections, devices, dictations, feed,
    files, given_files, given_logins, goals, group_files, group_messages, group_stops, groups, guest_artifacts,
    guest_chats, guest_comment_requests, guest_comments, guest_companions, guest_data, guest_feed, guest_invites,
    guest_limits, guest_links, guest_made_links, guest_messages, guest_pages, guest_sheets, guest_versions, guests,
    history_tools, images, imports, incoming_calls, invited_accounts, invites, joins, learning, list_exports,
    list_imports, lists, live_voice, mail_accounts, mail_codes, mail_writing, mailboxes, managed_apps,
    meeting_settings, meetings, memories, messages, model_choices, model_connections, model_tests, nano_files,
    nano_pictures, nanos, notifications, old_files, open_spaces, own_computer_codes, own_computers, page_apps,
    page_frames, page_links, page_nanos, page_records, page_sheets, page_versions, pages, passkey_logins, passkeys,
    passwords, pauses, payment_cards, payment_confirmations, payments, phone_calls, pin_places, pins, place_computers,
    place_files, place_keys, place_tests, privacy_notices, privacy_settings, push_subscriptions, queued_messages,
    queued_places, queues, readings, recordings, registered_apps, registrations, restored_memories, restored_records,
    restored_tasks, routine_github, routine_owners, routine_runs, routine_webhooks, routines, saved_logins, screens,
    screenshots, search_settings, searches, sent_messages, sessions, settings, setups, shared_memories, shares,
    side_chats, skill_imports, skill_settings, skill_updates, skill_vouches, skills, space_invites, space_members,
    spaces, spending_limits, sso_accounts, sso_confirmations, sso_logins, sso_settings, starter_skills, stops,
    subagent_stops, tailnets, task_comments, task_moves, tasks, telegram_accounts, telegram_bots, telegram_codes,
    terminals, tidying, timezones, uploads, usage, videos, voice_settings, vouches, waiting_mails, watches, welcome,
    work_histories,
};
use crate::http::middleware::{
    know_guest, limit_challenges, limit_confirmations, limit_joins, limit_pictures, limit_visits, refuse_nanos_browser,
    skip_joining,
};
use crate::services::chatgpt::CALLBACK_PATH;
use crate::services::voice::listen::MAX_MEGABYTES;

pub fn routes(route: &mut Router) {
    route.get("/invite", invites::show);
    route
        .post("/invite", invites::store)
        .middleware(Throttle::per_minute(30).bucket("invites"));

    // For guests, and for people who connect it to their account...
    route
        .get(sso::CALLBACK_PATH, sso_logins::show)
        .middleware(Throttle::per_minute(30).bucket("sso-answers"));

    route.middleware(RedirectIfAuthenticated).group(|route| {
        route.get("/login", sessions::create);
        route.post("/login", sessions::store);
        route
            .middleware(Throttle::per_minute(30).bucket("passkey-logins"))
            .group(|route| {
                route.post("/login/passkey/challenge", passkey_logins::create);
                route.post("/login/passkey", passkey_logins::store);
            });
        route
            .post("/login/sso", sso_logins::store)
            .middleware(Throttle::per_minute(30).bucket("sso"));
        route.get("/register", registrations::create);
        route.post("/register", registrations::store);
        route
            .post("/invite/account", invited_accounts::store)
            .middleware(Throttle::per_minute(10).bucket("invited-accounts"));
    });

    route.middleware(Authenticate).group(|route| {
        route.post("/logout", sessions::destroy);
        route.post("/invite/join", joins::store);

        route.get("/", nanos::index);
        route.get("/welcome", welcome::show);
        route.get("/welcome/{step}", welcome::step);
        route.delete("/welcome", welcome::destroy);
        // The model gets a minute, and it costs someone something each time...
        route
            .post("/welcome/model-test", model_tests::store)
            .middleware(Timeout::after(90.seconds()))
            .middleware(Throttle::per_minute(10).bucket("model-tests"));
        route.delete("/setup", setups::destroy);
        route.get("/share", shares::create);
        route.get("/nanos/new", nanos::create);
        route
            .post("/nanos", nanos::store)
            .middleware(LimitUploads::megabytes(nano_pictures::MAX_REQUEST_MEGABYTES));
        route.get("/import", imports::create);
        route
            .middleware(Timeout::after(2.minutes()))
            .middleware(LimitUploads::megabytes(imports::MAX_REQUEST_MEGABYTES))
            .middleware(Throttle::per_minute(20).bucket("nano-imports"))
            .group(|route| {
                route.post("/import/preview", imports::preview);
                route.post("/import", imports::store);
            });
        route.get("/nanos/{nano}", nanos::show);
        route.patch("/nanos/{nano}", nanos::update);
        route.post("/nanos/{nano}/chats", side_chats::store);
        route.get("/chats/{side_chat}", side_chats::show);
        route.patch("/chats/{side_chat}", side_chats::update);
        route.delete("/chats/{side_chat}", side_chats::destroy);
        route.post("/chats/{side_chat}/stop", stops::side_chat);
        route.post("/chats/{side_chat}/queue", queues::side_chat);
        route.post("/chats/{side_chat}/read", chat_reads::side_chat);
        route
            .post("/nanos/{nano}/picture", nano_pictures::store)
            .middleware(LimitUploads::megabytes(nano_pictures::MAX_REQUEST_MEGABYTES));
        route.get("/nanos/{nano}/pictures/{picture}", nano_pictures::show);
        // It may have to wait for an import that's read, and looks through everything for keys itself...
        route.middleware(Timeout::after(2.minutes())).group(|route| {
            // The page also reads this again whenever a nano does something, so it has a limit of its own...
            route.get("/nanos/{nano}/export", nano_files::create);
            route
                .post("/nanos/{nano}/export", nano_files::store)
                .middleware(Throttle::per_minute(20).bucket("nano-exports"));
        });
        // Removing a container and its files can be slow...
        route
            .delete("/nanos/{nano}", nanos::destroy)
            .middleware(Timeout::after(2.minutes()));

        route
            .post("/nanos/{nano}/messages", messages::store)
            .middleware(LimitUploads::megabytes(messages::MAX_REQUEST_MEGABYTES));
        route
            .post("/chats/{side_chat}/messages", messages::side_chat)
            .middleware(LimitUploads::megabytes(messages::MAX_REQUEST_MEGABYTES));
        route.get("/nanos/{nano}/uploads/{upload}", uploads::show);
        route.get("/approvals", approval_queue::index);
        route.get("/search", searches::index);
        route.post("/nanos/{nano}/approvals", approvals::store);
        route.post("/nanos/{nano}/logins", given_logins::store);
        route.post("/nanos/{nano}/payments", payments::store);
        route.post("/nanos/{nano}/stop", stops::store);
        route.post("/subagents/{subagent}/stop", subagent_stops::store);
        route.post("/coding-sessions/{coding_session}/stop", coding_stops::store);
        route.put("/nanos/{nano}/model", model_choices::nano);

        // The provider gets a minute and a half, and the sound has to get there first...
        route
            .post("/dictation", dictations::store)
            .middleware(LimitUploads::megabytes(MAX_MEGABYTES))
            .middleware(Timeout::after(3.minutes()))
            .middleware(Throttle::per_minute(20).bucket("dictation"));

        // Reading aloud costs whoever listens, and a provider gets a minute for each piece...
        route
            .post("/nanos/{nano}/readings", readings::store)
            .middleware(Throttle::per_minute(30).bucket("readings"));
        route
            .post("/chats/{side_chat}/readings", readings::side_chat)
            .middleware(Throttle::per_minute(30).bucket("readings"));
        route
            .post("/groups/{group}/readings", readings::group)
            .middleware(Throttle::per_minute(30).bucket("readings"));
        route
            .post("/settings/voice/sample", readings::sample)
            .middleware(Throttle::per_minute(30).bucket("readings"));
        route
            .get("/readings/{reading}/{piece}", readings::show)
            .middleware(Timeout::after(2.minutes()));
        route.delete("/readings/{reading}", readings::destroy);

        // The first start may have to download the image...
        route
            .put("/nanos/{nano}/computer", computers::update)
            .middleware(Timeout::after(5.minutes()));
        route
            .delete("/nanos/{nano}/computer", computers::destroy)
            .middleware(Timeout::after(2.minutes()));
        route.post("/nanos/{nano}/computer/files", old_files::store);
        route
            .put("/nanos/{nano}/tailnet", tailnets::update)
            .middleware(Timeout::after(5.minutes()));
        route
            .delete("/nanos/{nano}/tailnet", tailnets::destroy)
            .middleware(Timeout::after(5.minutes()));
        route.get("/nanos/{nano}/files", files::show);
        route
            .post("/nanos/{nano}/files", files::store)
            .middleware(LimitUploads::megabytes(26))
            .middleware(Timeout::after(2.minutes()));
        route
            .delete("/nanos/{nano}/files", files::destroy)
            .middleware(Timeout::after(2.minutes()));
        route.get("/nanos/{nano}/files/image", images::show);
        route.get("/nanos/{nano}/files/video", videos::show);
        route.get("/nanos/{nano}/screen", screens::show);
        route.get("/nanos/{nano}/terminal", terminals::show);
        route.get("/nanos/{nano}/talk", live_voice::talk);
        route.get("/nanos/{nano}/screenshots/{screenshot}", screenshots::show);
        route.get("/nanos/{nano}/recordings/{recording}", recordings::show);
        route.get("/nanos/{nano}/given/{shared_file}", given_files::show);
        route.post("/nanos/{nano}/archive", archives::store);
        route.delete("/nanos/{nano}/archive", archives::destroy);
        route.post("/nanos/{nano}/read", chat_reads::nano);
        route.post("/nanos/{nano}/pin", pins::nano);
        route.delete("/nanos/{nano}/pin", pins::unpin_nano);
        route.put("/nanos/{nano}/pin/place", pin_places::nano);
        route.post("/nanos/{nano}/memories", memories::store);
        route.patch("/memories/{memory}", memories::update);
        route.delete("/memories/{memory}", memories::destroy);
        route.post("/tidyings/{tidying}/restore", restored_memories::store);

        route.post("/nanos/{nano}/queue", queues::nano);
        route.post("/groups/{group}/queue", queues::group);
        route.patch("/queued-messages/{queued_message}", queued_messages::update);
        route.delete("/queued-messages/{queued_message}", queued_messages::destroy);
        route.put("/queued-messages/{queued_message}/place", queued_places::update);
        route.post("/queued-messages/{queued_message}/send", sent_messages::store);

        route.post("/goals/{goal}/pause", goals::pause);
        route.post("/goals/{goal}/resume", goals::resume);
        route.delete("/goals/{goal}", goals::destroy);
        route.delete("/meetings/{meeting}", meetings::destroy);
        route.post("/calls/{phone_call}/messages", phone_calls::say);
        route.delete("/calls/{phone_call}", phone_calls::destroy);

        route.get("/groups/new", groups::create);
        route.post("/groups", groups::store);
        route.get("/groups/{group}", groups::show);
        route.patch("/groups/{group}", groups::update);
        route.delete("/groups/{group}", groups::destroy);
        route.post("/groups/{group}/messages", group_messages::store);
        route.post("/questions/{question}/answer", answers::store);
        route.get("/groups/{group}/files/{shared_file}", group_files::show);
        route.post("/groups/{group}/stop", group_stops::store);
        route.post("/groups/{group}/read", chat_reads::group);
        route.post("/groups/{group}/pin", pins::group);
        route.delete("/groups/{group}/pin", pins::unpin_group);
        route.put("/groups/{group}/pin/place", pin_places::group);

        route.post("/nanos/{nano}/routines", routines::store);
        route.patch("/routines/{routine}", routines::update);
        route.delete("/routines/{routine}", routines::destroy);
        route.post("/routines/{routine}/owner", routine_owners::store);
        route.post("/routines/{routine}/run", routine_runs::store);
        route.delete("/routines/{routine}/run", routine_runs::destroy);
        route.post("/routines/{routine}/vouch", vouches::store);
        route.post("/routines/{routine}/webhook", routine_webhooks::store);
        route.delete("/routines/{routine}/webhook", routine_webhooks::destroy);
        route.post("/routines/{routine}/github", routine_github::store);
        route.delete("/routines/{routine}/github", routine_github::destroy);

        route.get("/pages/{page}", pages::show);
        route.get("/pages/{page}/app", page_apps::show);
        route.get("/pages/{page}/manifest", app_manifests::page);
        route.post("/pages/{page}/pin", pins::page);
        route.delete("/pages/{page}/pin", pins::unpin_page);
        route.put("/pages/{page}/pin/place", pin_places::page);
        route.patch("/pages/{page}", pages::update);
        route.delete("/pages/{page}", pages::destroy);
        route.get("/pages/{page}/pictures/{picture}", pages::picture);
        route.post("/pages/{page}/versions", page_versions::store);
        route.put("/pages/{page}/sheet", page_sheets::update);
        route.put("/pages/{page}/link", page_links::update);
        route.delete("/pages/{page}/link", page_links::destroy);
        route
            .post("/pages/{page}/guest-links", guest_links::store)
            .middleware(Throttle::per_hour(60).bucket("new-guest-links"));
        route.delete("/guest-links/{guest_link}", guest_links::destroy);
        route.put("/pages/{page}/guest-limit", guest_limits::update);
        route.patch("/guests/{page_guest}", guests::update);
        route.delete("/guests/{page_guest}", guests::destroy);
        route.put("/pages/{page}/nanos/{other}", page_nanos::update);
        route.get("/guests/{page_guest}/chat", guest_chats::show);
        route.post("/guests/{page_guest}/chat", guest_chats::store);
        route.delete("/guests/{page_guest}/chat", guest_chats::destroy);

        // Enough for someone who types fast, and an end to anything that doesn't stop...
        route
            .middleware(Throttle::per_minute(120).bucket("records"))
            .group(|route| {
                route.post("/pages/{page}/records", page_records::store);
                route.patch("/pages/{page}/records/{record}", page_records::update);
                route.delete("/pages/{page}/records/{record}", page_records::destroy);
                route.post("/lists/{list}/records/{record}/restore", restored_records::store);
                route.post(
                    "/lists/{list}/deletions/{deletion}/restore",
                    restored_records::store_all,
                );
                route.delete("/lists/{list}/imports/{import}", list_imports::destroy);
            });

        // An artifact saves by itself, and has a bug now and then...
        route
            .middleware(Throttle::per_minute(120).bucket("artifact-data"))
            .group(|route| {
                route.put("/pages/{page}/data", artifact_data::update);
                route.delete("/pages/{page}/data", artifact_data::destroy);
                route.delete("/pages/{page}/data/mine", artifact_data::destroy_own);
            });

        // One that's open only reports a few, but it may be a stranger's script that has them reported...
        route
            .middleware(Throttle::per_minute(30).bucket("artifact-problems"))
            .group(|route| {
                route.post("/pages/{page}/problems", artifact_problems::store);
            });
        route.delete("/pages/{page}/problems", artifact_problems::destroy);
        route.post("/pages/{page}/messages", artifact_messages::store);

        route
            .middleware(Throttle::per_minute(60).bucket("artifact-comments"))
            .group(|route| {
                route.post("/pages/{page}/comments", artifact_comments::store);
                route.post("/pages/{page}/comment-requests", comment_requests::store);
                route.patch("/artifact-comments/{artifact_comment}", artifact_comments::update);
            });
        route.delete("/artifact-comments/{artifact_comment}", artifact_comments::destroy);

        route.get("/spaces/{space}/tasks", tasks::index);
        route
            .middleware(Throttle::per_minute(120).bucket("tasks"))
            .group(|route| {
                route.post("/spaces/{space}/tasks", tasks::store);
                route.patch("/tasks/{task}", tasks::update);
                route.delete("/tasks/{task}", tasks::destroy);
                route.post("/tasks/{task}/restore", restored_tasks::store);
                route.post("/tasks/{task}/comments", task_comments::store);
                route.delete("/comments/{task_comment}", task_comments::destroy);
                route.delete("/moves/{task_change}", task_moves::destroy);
            });

        route.get("/lists/{list}", lists::show);
        route.delete("/lists/{list}", lists::destroy);
        route.get("/lists/{list}/export", list_exports::show);
        route
            .post("/lists/{list}/import", list_imports::store)
            .middleware(LimitUploads::megabytes(2))
            .middleware(Throttle::per_minute(10).bucket("imports"));

        route.get("/settings", settings::index);
        route.get("/settings/general", settings::general);
        route.get("/settings/appearance", settings::appearance);
        route.get("/settings/memory", shared_memories::index);
        route.post("/spaces/{space}/memories", shared_memories::store);
        route.get("/settings/space", spaces::index);
        route.post("/spaces", spaces::store);
        route.patch("/spaces/{space}", spaces::update);
        route.delete("/spaces/{space}", spaces::destroy);
        route.post("/spaces/{space}/open", open_spaces::store);
        route
            .post("/spaces/{space}/invites", space_invites::store)
            .middleware(Throttle::per_hour(60).bucket("new-invites"));
        route.delete("/invites/{space_invite}", space_invites::destroy);
        route.put("/members/{space_member}/owner", space_members::update);
        route.delete("/members/{space_member}", space_members::destroy);
        route.get("/settings/skills", skills::index);
        route.post("/settings/skills", skills::store);
        route.get("/settings/skills/new", skills::create);
        route.get("/settings/skills/starters/{name}", starter_skills::show);
        route.post("/settings/skills/starters/{name}", starter_skills::store);
        route.get("/settings/skills/{skill}", skills::show);
        route.put("/settings/skills/{skill}", skills::update);
        route.patch("/settings/skills/{skill}", skill_settings::update);
        route.delete("/settings/skills/{skill}", skills::destroy);
        route.put("/settings/learning", learning::update);
        route.put("/settings/tidying", tidying::update);
        route.post("/settings/skills/{skill}/vouch", skill_vouches::store);
        // GitHub may take its time...
        route.middleware(Timeout::after(2.minutes())).group(|route| {
            route.get("/settings/skills/github", skill_imports::create);
            route.post("/settings/skills/github", skill_imports::store);
            route.get("/settings/skills/{skill}/update", skill_updates::show);
            route.put("/settings/skills/{skill}/update", skill_updates::update);
        });
        route.get("/settings/usage", usage::index);
        route.put("/settings/spending-limit", spending_limits::update);
        route.post("/settings/pause", pauses::store);
        route.delete("/settings/pause", pauses::destroy);
        route.get("/settings/models", model_connections::index);
        route.post("/settings/models", model_connections::store);
        route.get("/settings/chatgpt/sign-in", chatgpt_sign_ins::create);
        route.post("/settings/chatgpt/sign-in", chatgpt_sign_ins::store);
        route.put("/settings/models/{model_connection}", model_connections::update);
        route.delete("/settings/models/{model_connection}", model_connections::destroy);
        route.post("/settings/models/{model_connection}/test", connection_tests::store);
        route.put("/settings/main-model", model_choices::main);
        route.put("/settings/backup-model", model_choices::backup);
        route.put("/settings/picture-model", model_choices::pictures);
        route.put("/settings/special-models/{specialty}", model_choices::special);
        route.put("/settings/effort", model_choices::effort);
        route.put("/settings/summaries", model_choices::summaries);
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
        route.get("/settings/backups", backups::index);
        route.put("/settings/backups", backups::update);
        route.post("/settings/backups", backups::store);
        route.delete("/settings/backups/{backup}", backups::destroy);
        route
            .post("/settings/backups/{backup}/download", backup_downloads::store)
            .middleware(Throttle::per_minute(5).bucket("backup-downloads"));
        route.get("/settings/backups/{backup}/download", backup_downloads::show);
        route.get("/settings/login", passkeys::index);
        route
            .post("/settings/login/confirm", confirmations::store)
            .middleware(limit_confirmations);
        route
            .post(
                "/settings/login/confirm/passkey/challenge",
                confirmations::create_passkey,
            )
            .middleware(limit_challenges);
        // Without a limit of its own, because nobody can guess what a device signs...
        route.post("/settings/login/confirm/passkey", confirmations::store_passkey);
        route
            .post("/payments/confirm", payment_confirmations::store)
            .middleware(limit_confirmations);
        route
            .post("/payments/confirm/passkey/challenge", confirmations::create_passkey)
            .middleware(limit_challenges);
        route.post("/payments/confirm/passkey", payment_confirmations::store_passkey);
        route
            .middleware(Throttle::per_minute(30).bucket("passkeys"))
            .group(|route| {
                route.post("/settings/passkeys/challenge", passkeys::create);
                route.post("/settings/passkeys", passkeys::store);
            });
        route.middleware(Throttle::per_minute(30).bucket("sso")).group(|route| {
            route.post("/settings/login/confirm/sso", sso_confirmations::store);
            route.post("/payments/confirm/sso", payment_confirmations::store_sso);
            route.post("/settings/login/sso", sso_accounts::store);
        });
        route.delete("/settings/login/sso", sso_accounts::destroy);
        route.get("/settings/sso", sso_settings::show);
        route.put("/settings/sso", sso_settings::update);
        route.delete("/settings/sso", sso_settings::destroy);
        route.delete("/settings/sso/accounts/{sso_account}", sso_settings::disconnect);
        route.post("/settings/sso/required", sso_settings::require);
        route.delete("/settings/sso/required", sso_settings::stop_requiring);
        route.patch("/settings/passkeys/{passkey}", passkeys::update);
        route.delete("/settings/passkeys/{passkey}", passkeys::destroy);
        route.put("/settings/login/password", passwords::update);
        route.delete("/settings/login/devices", devices::destroy);
        route.get("/settings/timezone", settings::timezone);
        route.put("/settings/timezone", timezones::update);
        route.get("/settings/approvals", approval_settings::index);
        route.put("/settings/approvals", approval_settings::update);
        route.put("/settings/approval-model", model_choices::approvals);
        route.post("/settings/approval-rules", approval_rules::store);
        route.patch("/settings/approval-rules/{approval_rule}", approval_rules::update);
        route.delete("/settings/approval-rules/{approval_rule}", approval_rules::destroy);

        route.get("/settings/privacy", privacy_settings::show);
        route.put("/settings/artifacts", artifact_settings::update);
        route.post("/settings/privacy/notice", privacy_notices::store);
        route.delete("/settings/privacy/notice", privacy_notices::destroy);

        route.get("/settings/coding", coding_computers::index);
        route.delete("/settings/coding", coding_computers::destroy);
        route.get("/settings/coding/terminal", coding_terminals::show);
        route.post("/settings/coding/workplaces", coding_workplaces::store);
        route.put(
            "/settings/coding/workplaces/{coding_workplace}",
            coding_workplaces::update,
        );
        route.delete(
            "/settings/coding/workplaces/{coding_workplace}",
            coding_workplaces::destroy,
        );
        route.get("/settings/my-computers", own_computers::index);
        route.post("/settings/my-computers/codes", own_computer_codes::store);
        route.put("/settings/my-computers/{own_computer}", own_computers::update);
        route.delete("/settings/my-computers/{own_computer}", own_computers::destroy);
        route.get("/settings/keychain", saved_logins::index);
        route.post("/settings/keychain", saved_logins::store);
        route.put("/settings/keychain/{saved_login}", saved_logins::update);
        route.delete("/settings/keychain/{saved_login}", saved_logins::destroy);
        route.post("/settings/payment-cards", payment_cards::store);
        route.put("/settings/payment-cards/{payment_card}", payment_cards::update);
        route.delete("/settings/payment-cards/{payment_card}", payment_cards::destroy);

        route.get("/settings/history", work_histories::show);
        route.get("/settings/history/tools", history_tools::show);
        route.post("/settings/history", work_histories::store);
        route.patch("/settings/history", work_histories::update);
        route.delete("/settings/history", work_histories::destroy);
        route.get("/settings/search", search_settings::show);
        route.put("/settings/search", search_settings::update);
        route.delete("/settings/search/key", search_settings::forget_key);
        route.get("/settings/calls", call_settings::show);
        route.put("/settings/calls", call_settings::update);
        route.delete("/settings/calls", call_settings::destroy);
        route.post("/settings/calls/phone", incoming_calls::link);
        route.patch("/settings/calls/phone", incoming_calls::update);
        route.delete("/settings/calls/phone", incoming_calls::destroy);
        route.get("/settings/meetings", meeting_settings::show);
        route.put("/settings/meetings", meeting_settings::update);
        route.delete("/settings/meetings", meeting_settings::destroy);
        route.get("/settings/voice", voice_settings::show);
        route.patch("/settings/voice", voice_settings::update);
        route.put("/settings/voice/model", voice_settings::model);
        route.put("/settings/voice/speaker", voice_settings::speaker);
        route.put("/settings/voice/live", voice_settings::live);
        route.get("/settings/messaging", telegram_accounts::index);
        route.patch("/settings/messaging/account", telegram_accounts::update);
        route.delete("/settings/messaging/account", telegram_accounts::destroy);
        route.post("/settings/messaging/code", telegram_codes::store);
        route.put("/settings/messaging/bot", telegram_bots::update);
        route.delete("/settings/messaging/bot", telegram_bots::destroy);
        route.put("/settings/messaging/apps/slack", chat_apps::slack);
        route.patch("/settings/messaging/apps/slack", chat_apps::update_slack);
        route.put("/settings/messaging/apps/whatsapp", chat_apps::whatsapp);
        route.put("/settings/messaging/apps/teams", chat_apps::teams);
        route.get("/settings/messaging/apps/teams/package", chat_apps::teams_package);
        route.put("/settings/messaging/apps/lark", chat_apps::lark);
        route.put("/settings/messaging/apps/sms", chat_apps::sms);
        route.delete("/settings/messaging/apps/{chat_app}", chat_apps::destroy);
        route.post("/settings/messaging/apps/{chat_app}/code", chat_accounts::store);
        route.patch("/settings/messaging/apps/{chat_app}/account", chat_accounts::update);
        route.delete("/settings/messaging/apps/{chat_app}/account", chat_accounts::destroy);
        route.put("/settings/messaging/mailbox", mailboxes::update);
        route.delete("/settings/messaging/mailbox", mailboxes::destroy);
        route.put("/settings/messaging/mailbox/writing", mail_writing::update);
        route.post("/settings/messaging/address/code", mail_codes::store);
        route
            .post("/settings/messaging/address", mail_accounts::store)
            .middleware(Throttle::per_minute(10).bucket("mail-codes"));
        route.patch("/settings/messaging/address", mail_accounts::update);
        route.delete("/settings/messaging/address", mail_accounts::destroy);
        route.delete("/settings/messaging/address/notes", mail_accounts::read);
        route.post("/settings/messaging/mails/{waiting_mail}", waiting_mails::update);
        route.delete("/settings/messaging/mails/{waiting_mail}", waiting_mails::destroy);
        route.get("/settings/notifications", settings::notifications);
        route.put("/settings/notifications", notifications::update);
        route.post("/settings/notifications/devices", push_subscriptions::store);
        route.delete(
            "/settings/notifications/devices/{push_subscription}",
            push_subscriptions::destroy,
        );

        route.get("/settings/connections/apis/new", apis::create);
        route
            .middleware(Timeout::after(2.minutes()))
            .middleware(LimitBody::bytes(apis::MAX_BODY_BYTES))
            .group(|route| {
                route.post("/settings/connections/apis/preview", apis::preview);
                route.post("/settings/connections/apis", apis::store);
            });

        // Someone else's server may take its time...
        route.middleware(Timeout::after(2.minutes())).group(|route| {
            route.post("/settings/connections", connections::store);
            route.get(sign_ins::CALLBACK_PATH, connection_sign_ins::show);
            route.post("/settings/connections/{mcp_server}/sign-in", connection_sign_ins::store);
            route.post("/settings/connections/{mcp_server}/check", connection_checks::store);
            route.put("/settings/composio", managed_apps::update);
            route.post("/settings/composio/apps", managed_apps::store);
            route.get(managed::CALLBACK_PATH, managed_apps::show);
            route.post("/settings/registered-apps", registered_apps::store);
            route.put("/settings/registered-apps/{registered_app}", registered_apps::update);
        });
        route.delete("/settings/composio", managed_apps::destroy);
        route.delete("/settings/registered-apps/{registered_app}", registered_apps::destroy);
        route.post(
            "/settings/registered-apps/{registered_app}/share",
            registered_apps::share,
        );
        route.get("/settings/connections", connections::index);
        route.get("/settings/connections/{mcp_server}", connections::show);
        route.patch("/settings/connections/{mcp_server}", connections::update);
        route.delete("/settings/connections/{mcp_server}", connections::destroy);
        route.put("/settings/connections/{mcp_server}/tools", connection_tools::update);
    });

    // For whoever has the link. `guard_shared_pages` adds what these answer with. A visit leaves
    // nothing behind, neither here nor in a cookie...
    route
        .without_middleware::<PreventRequestForgery>()
        .without_middleware::<StartSession>()
        .without_middleware::<refuse_nanos_browser>()
        .group(|route| {
            route.get("/p/frame", page_frames::show);
            route.get("/p/{key}", page_links::show).middleware(limit_visits);
            route
                .get("/p/{key}/pictures/{picture}", page_links::picture)
                .middleware(limit_pictures);
            route
                .get("/app-icons/{colour}/{sign}/{size}", app_icons::show)
                .middleware(limit_pictures);
        });

    // For someone who joined by a link, without an account. They have a session, but it says nothing about them:
    // `know_guest` goes by the cookie of this one artifact, and everyone else gets a 404...
    route.middleware(skip_joining).group(|route| {
        route
            .get("/guest/{page}/join", guest_invites::show)
            .middleware(limit_visits);
        route.middleware(limit_joins).group(|route| {
            route.post("/guest/{page}/join", guest_invites::store);
            route.post("/guest/{page}", guest_pages::store);
        });
    });
    route.middleware(know_guest).group(|route| {
        route.get("/guest/{page}", guest_pages::show);
        route.get("/guest/{page}/app", guest_pages::show);
        route.get("/guest/{page}/manifest", app_manifests::guest);
        route.delete("/guest/{page}", guest_pages::destroy);
        route.get("/guest/{page}/pictures/{picture}", guest_pages::picture);
        route.get("/guest/{page}/feed", guest_feed::show);
        route.put("/guest/{page}/data", guest_data::update);
        route.post("/guest/{page}/messages", guest_messages::store);
        route.delete("/guest/{page}/messages", guest_messages::destroy);
        route.post("/guest/{page}/versions", guest_versions::store);
        route.put("/guest/{page}/sheet", guest_sheets::update);
        route.post("/guest/{page}/comments", guest_comments::store);
        route.patch("/guest/{page}/comments/{comment}", guest_comments::update);
        route.delete("/guest/{page}/comments/{comment}", guest_comments::destroy);
        route.post("/guest/{page}/comment-requests", guest_comment_requests::store);
        route
            .post("/guest/{page}/links", guest_made_links::store)
            .middleware(Throttle::per_hour(60).bucket("links-by-guests"));
        route.delete("/guest/{page}/links/{link}", guest_made_links::destroy);
        route.patch("/guest/{page}/guests/{guest}", guest_companions::update);
        route.delete("/guest/{page}/guests/{guest}", guest_companions::destroy);
        route.delete("/guest/{page}/artifact", guest_artifacts::destroy);
    });

    // Read by the servers people sign in to, which have no account here...
    route.get(sign_ins::DOCUMENT_PATH, connection_sign_ins::document);

    // OpenAI comes back to 127.0.0.1, where someone who uses localhost isn't logged in...
    route.get(CALLBACK_PATH, chatgpt_sign_ins::show);

    // Answers guests itself, so logging in never lands someone on a stream...
    route.get("/feed", feed::show);
    route.get("/nanos/{nano}/watch", watches::nano);
    route.get("/chats/{side_chat}/watch", watches::side_chat);
    route.get("/groups/{group}/watch", watches::group);
    route.get("/approvals/watch", watches::approvals);

    route.fallback(async || laravel::abort(404));
}
