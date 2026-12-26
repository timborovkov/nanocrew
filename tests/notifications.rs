use std::sync::{Arc, Mutex};
use std::time::Duration;

use app::actions::nanos::open_conversation;
use app::actions::{groups, members, nano_choices, nanos, routine_runs, routines, runs};
use app::ai::NanoAgent;
use app::models::{
    ApprovalMode, ChatId, Nano, Notify, Person, PushKey, PushMessage, PushSubscription, Routine, Run, RunStatus,
    SpaceMember, Subagent, TelegramAccount, TelegramOutgoing, Trigger, User,
};
use app::services::runner::Runner;
use app::services::sandbox::Sandbox;
use app::services::watchers::{Looking, Watchers};
use app::testing::{owner, space_of};
use base64::prelude::{BASE64_URL_SAFE_NO_PAD, Engine};
use laravel::ai::{Agent, Reply};
use laravel::http::client::{self, Request};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::Value;

/// A browser's address at a push service, and its keys.
const ENDPOINT: &str = "https://push.test/send/abc";
const KEY: &str = "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4";
const AUTH: &str = "BTBZMqHH6r4Tts7J_aSIgg";

async fn settle(nano: &Nano) -> laravel::Result<()> {
    let runner = laravel::resolve::<Runner>().await?;

    for _ in 0..6000 {
        if !runner.is_active(nano.id) {
            return Ok(());
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("the nano never finished");
}

async fn nano(trusted: bool) -> laravel::Result<(User, Nano)> {
    let user = User::factory().create().await?;
    let factory = Nano::factory().of(&user);
    let mut nano = if trusted { factory.trusted() } else { factory }.create().await?;

    update!(nano { name: "Ada" }).await?;
    open_conversation(&nano).await?;

    Ok((user, nano))
}

async fn another(user: &User, name: &str) -> laravel::Result<Nano> {
    let mut nano = Nano::factory().of(user).trusted().create().await?;
    update!(nano { name: name }).await?;
    open_conversation(&nano).await?;

    Ok(nano)
}

fn browser(endpoint: &str) -> Value {
    json!({ "endpoint": endpoint, "key": KEY, "auth": AUTH, "device": "Firefox on Linux" })
}

async fn subscribe(app: &Application, user: &User) -> laravel::Result<PushSubscription> {
    app.post("/settings/notifications/devices")
        .acting_as(user)
        .json(browser(ENDPOINT))
        .await
        .assert_redirect();

    PushSubscription::query()
        .filter(PushSubscription::user_id.eq(user.id))
        .first_or_fail()
        .await
}

/// Work that takes a while, so it counts as long.
async fn long_work(app: &Application, nano: &Nano) -> laravel::Result<()> {
    long_work_for(app, nano, owner(nano).await?).await
}

async fn long_work_for(app: &Application, nano: &Nano, person: impl Into<Person>) -> laravel::Result<()> {
    let runner = laravel::resolve::<Runner>().await?;
    let held = runner.reserve(nano.id);
    runs::enqueue(nano, person, Trigger::Message, "Take your time").await?;
    app.travel(2.minutes());
    drop(held);
    runs::start(nano).await?;

    settle(nano).await
}

async fn queued() -> laravel::Result<Vec<Value>> {
    let messages = PushMessage::query().order_by(PushMessage::id.asc()).get().await?;

    messages
        .iter()
        .map(|message| Ok(serde_json::from_str(&message.payload)?))
        .collect()
}

/// A push service that answers with these, and then takes everything.
fn push_service(answers: &[u16]) -> (client::HttpFake, Arc<Mutex<Vec<Request>>>) {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&requests);
    let answers = Mutex::new(Vec::from(answers).into_iter());

    let fake = client::fake()
        .with("push.test/*", move |request: &Request| {
            seen.lock().expect("lock").push(request.clone());
            let status = answers.lock().expect("lock").next().unwrap_or(201);

            client::response().status(status)
        })
        .prevent_stray_requests();

    (fake, requests)
}

#[laravel::test]
async fn a_browser_goes_back_to_the_page_it_was_on(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for (from, to) in [
        (Some("/welcome/nano"), "/welcome/nano"),
        (Some("/settings/general"), "/settings/general"),
        (Some("https://evil.test/page"), "/"),
        (None, "/settings/general"),
    ] {
        let sent = app.post("/settings/notifications/devices").acting_as(&user);
        let sent = match from {
            Some(from) => sent.from(from),
            None => sent,
        };
        sent.json(browser(ENDPOINT)).await.assert_redirect_to(to);
    }

    Ok(())
}

#[laravel::test]
async fn a_long_task_that_is_done_reaches_the_browser(app: Application) -> laravel::Result<()> {
    let (_push, requests) = push_service(&[]);
    let _model = NanoAgent::fake()
        .reply("Quick.")
        .reply("**All** sorted.")
        .prevent_stray_prompts();
    let (user, nano) = nano(true).await?;
    subscribe(&app, &user).await?;

    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Hi").await?;
    settle(&nano).await?;
    assert!(queued().await?.is_empty());

    long_work(&app, &nano).await?;

    // It doesn't say who or what, until its owner turns that on...
    let notice = queued().await?.remove(0);
    assert_eq!(notice["body"], json!("A nano is done."));
    assert!(!notice.to_string().contains("Ada"));
    assert_eq!(notice["url"], json!(format!("/nanos/{}", nano.id)));

    app.tick("send-notifications").await?;
    assert!(queued().await?.is_empty());

    let requests = requests.lock().expect("lock");
    let [request] = requests.as_slice() else {
        panic!("{} requests", requests.len());
    };
    assert!(request.has_header("content-encoding", "aes128gcm"));
    assert!(!String::from_utf8_lossy(request.body()).contains("nano"));

    Ok(())
}

#[laravel::test]
async fn names_and_messages_show_only_when_turned_on(app: Application) -> laravel::Result<()> {
    let _model = NanoAgent::fake().reply("**All** sorted.").prevent_stray_prompts();
    let (user, nano) = nano(true).await?;
    subscribe(&app, &user).await?;

    app.put("/settings/notifications")
        .acting_as(&user)
        .json(json!({ "private": false }))
        .await
        .assert_redirect();
    long_work(&app, &nano).await?;

    let notice = queued().await?.remove(0);
    assert_eq!(notice["title"], json!("Ada: done"));
    assert_eq!(notice["body"], json!("All sorted."));

    Ok(())
}

#[laravel::test]
async fn each_nano_has_its_own_choice(app: Application) -> laravel::Result<()> {
    let ask = || Reply::call("run_command", json!({ "command": "ls" }));
    let _model = NanoAgent::fake()
        .reply("One.")
        .script([ask()])
        .script([ask()])
        .prevent_stray_prompts();
    let (user, nano) = nano(false).await?;
    subscribe(&app, &user).await?;
    let choose = async |choice: &str| {
        app.patch(format!("/nanos/{}", nano.id))
            .acting_as(&user)
            .json(json!({ "notify": choice }))
            .await
    };

    choose("sometimes").await.assert_invalid(&["notify"]);
    choose("questions").await.assert_redirect();
    long_work(&app, &nano).await?;
    assert!(queued().await?.is_empty());

    long_work(&app, &nano).await?;
    assert_eq!(queued().await?[0]["body"], json!("A nano needs your answer."));

    PushMessage::query().delete().await?;
    runs::stop(&nano, &user).await?;
    choose("nothing").await.assert_redirect();
    assert_eq!(nano_choices::of(&nano, &user).await?.notify, Notify::Nothing);
    long_work(&app, &nano).await?;
    assert!(queued().await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn an_open_chat_needs_no_notification(app: Application) -> laravel::Result<()> {
    let _model = NanoAgent::fake().reply("One.").reply("Two.").prevent_stray_prompts();
    let (user, nano) = nano(true).await?;
    subscribe(&app, &user).await?;

    let watching = laravel::resolve::<Watchers>()
        .await?
        .watch(&user, ChatId::Nano(nano.id));
    long_work(&app, &nano).await?;
    assert!(queued().await?.is_empty());

    drop(watching);
    long_work(&app, &nano).await?;
    assert_eq!(queued().await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn everyone_in_a_space_hears_about_their_own_work(app: Application) -> laravel::Result<()> {
    let _model = NanoAgent::fake().reply_with(|_| "Done.".to_owned());
    let (ann, nano) = nano(true).await?;
    let ben = User::factory().create().await?;
    app::testing::join(&ben, nano.space_id).await?;
    nano_choices::set_mode(&nano, &ben, Some(ApprovalMode::Never)).await?;
    let anns = subscribe(&app, &ann).await?;
    app.post("/settings/notifications/devices")
        .acting_as(&ben)
        .json(browser("https://push.test/send/ben"))
        .await
        .assert_redirect();
    let heard = async || PushMessage::query().pluck(PushMessage::push_subscription_id).await;

    // Ben looking at the chat, or wanting to hear nothing, says nothing about Ann...
    let watching = laravel::resolve::<Watchers>().await?.watch(&ben, ChatId::Nano(nano.id));
    app.patch(format!("/nanos/{}", nano.id))
        .acting_as(&ben)
        .json(json!({ "notify": "nothing" }))
        .await
        .assert_redirect();
    long_work(&app, &nano).await?;
    assert_eq!(heard().await?, [anns.id]);
    drop(watching);
    long_work_for(&app, &nano, &ben).await?;
    assert_eq!(heard().await?, [anns.id]);

    nano_choices::set_notify(&nano, &ben, Notify::Everything).await?;
    long_work_for(&app, &nano, &ben).await?;
    assert_eq!(heard().await?.len(), 2);

    // What's still on its way to someone who leaves would name the nano...
    create!(TelegramAccount {
        user_id: ben.id,
        telegram_id: 77,
        name: "@ben",
        nano_id: Some(nano.id),
        notices: true,
    })
    .await?;
    let ben = SpaceMember::query()
        .filter(SpaceMember::user_id.eq(ben.id) & SpaceMember::space_id.eq(nano.space_id))
        .first_or_fail()
        .await?;
    members::remove(&ben, &ann).await?;
    assert_eq!(heard().await?, [anns.id]);
    assert_eq!(TelegramAccount::query().first_or_fail().await?.nano_id, None);

    Ok(())
}

#[laravel::test]
async fn only_the_owner_can_say_a_chat_is_open(app: Application) -> laravel::Result<()> {
    let (owner, nano) = nano(true).await?;
    let second = another(&owner, "Bo").await?;
    let other = User::factory().create().await?;
    let watch = format!("/nanos/{}/watch", nano.id);

    let group = groups::start(nano.space_id, &owner, "Launch", &[nano.id, second.id])
        .await?
        .expect("a group");
    let watch_group = format!("/groups/{}/watch", group.id);

    for (watch, chat) in [(&watch, ChatId::Nano(nano.id)), (&watch_group, ChatId::Group(group.id))] {
        app.get(watch).await.assert_unauthorized();
        app.get(watch).acting_as(&other).await.assert_not_found();
        assert!(!laravel::resolve::<Watchers>().await?.is_watched(&other, chat));
    }

    Ok(())
}

#[laravel::test]
async fn a_browser_that_is_gone_is_forgotten(app: Application) -> laravel::Result<()> {
    let (_push, _) = push_service(&[410]);
    let _model = NanoAgent::fake().reply("Done.").prevent_stray_prompts();
    let (user, nano) = nano(true).await?;
    subscribe(&app, &user).await?;

    long_work(&app, &nano).await?;
    app.tick("send-notifications").await?;

    assert_eq!(PushSubscription::query().count().await?, 0);
    assert!(queued().await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn a_key_that_cannot_work_holds_up_nobody(app: Application) -> laravel::Result<()> {
    let (_push, requests) = push_service(&[]);
    let _model = NanoAgent::fake().reply("Done.").prevent_stray_prompts();
    let (user, nano) = nano(true).await?;
    // The right length, but not a point on the curve...
    let nowhere = BASE64_URL_SAFE_NO_PAD.encode([&[4][..], &[1; 64]].concat());

    let mut wrong = browser("https://push.test/send/wrong");
    wrong["key"] = json!(nowhere);
    app.post("/settings/notifications/devices")
        .acting_as(&user)
        .json(wrong)
        .await
        .assert_invalid(&["endpoint"]);

    // Even if one is there already...
    let mut broken = subscribe(&app, &user).await?;
    update!(broken {
        endpoint: "https://push.test/send/wrong",
        public_key: nowhere
    })
    .await?;
    subscribe(&app, &user).await?;
    long_work(&app, &nano).await?;
    assert_eq!(queued().await?.len(), 2);
    app.tick("send-notifications").await?;

    assert_eq!(requests.lock().expect("lock").len(), 1);
    assert!(queued().await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn a_browser_goes_to_the_next_person_who_signs_in(app: Application) -> laravel::Result<()> {
    let _model = NanoAgent::fake().reply("Done.").prevent_stray_prompts();
    let (before, nano) = nano(true).await?;
    let after = User::factory().create().await?;
    subscribe(&app, &before).await?;
    let theirs = subscribe(&app, &after).await?;

    assert_eq!(
        PushSubscription::query().pluck(PushSubscription::id).await?,
        [theirs.id]
    );
    assert_eq!(theirs.user_id, after.id);
    long_work(&app, &nano).await?;
    assert!(queued().await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn nothing_is_sent_about_a_deleted_nano(app: Application) -> laravel::Result<()> {
    let _model = NanoAgent::fake().reply("Done.").prevent_stray_prompts();
    let (user, nano) = nano(true).await?;
    subscribe(&app, &user).await?;
    long_work(&app, &nano).await?;
    assert_eq!(queued().await?.len(), 1);

    nanos::retire(nano, &Sandbox::fake(), false).await?;
    assert!(queued().await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn links_to_what_is_in_the_general_settings_now_still_work(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for (old, new) in [
        ("/settings/appearance", "/settings/general"),
        ("/settings/timezone", "/settings/general#timezone"),
        ("/settings/notifications", "/settings/general#notifications"),
    ] {
        app.get(old).acting_as(&user).await.assert_redirect_to(new);
    }

    for page in ["/settings", "/settings/general"] {
        app.get(page)
            .acting_as(&user)
            .await
            .assert_inertia()
            .component("Settings/General")
            .equals("version", env!("CARGO_PKG_VERSION"));
    }

    Ok(())
}

#[laravel::test]
async fn keys_from_another_app_key_are_replaced(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    app.get("/settings/general").acting_as(&user).await.assert_ok();
    subscribe(&app, &user).await?;
    let mut key = PushKey::query().first_or_fail().await?;
    update!(key {
        encrypted_private_key: "from another APP_KEY"
    })
    .await?;

    app.get("/settings/general")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_dont_see("Firefox on Linux");
    assert_eq!(PushSubscription::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_push_service_that_is_down_is_tried_again(app: Application) -> laravel::Result<()> {
    let (_push, requests) = push_service(&[503]);
    let _model = NanoAgent::fake().reply("Done.").prevent_stray_prompts();
    let (user, nano) = nano(true).await?;
    subscribe(&app, &user).await?;

    long_work(&app, &nano).await?;
    app.tick("send-notifications").await?;
    app.tick("send-notifications").await?;
    assert_eq!(requests.lock().expect("lock").len(), 1);

    app.travel(11.seconds());
    app.tick("send-notifications").await?;
    assert_eq!(requests.lock().expect("lock").len(), 2);
    assert!(queued().await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn a_browser_cannot_point_the_server_inside(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for endpoint in [
        "http://push.test/x",
        "https://127.0.0.1/x",
        "https://192.168.1.4/x",
        "https://169.254.169.254/latest",
        "nonsense",
    ] {
        app.post("/settings/notifications/devices")
            .acting_as(&user)
            .json(browser(endpoint))
            .await
            .assert_invalid(&["endpoint"]);
    }

    let mut wrong = browser(ENDPOINT);
    wrong["key"] = json!("AAAA");
    app.post("/settings/notifications/devices")
        .acting_as(&user)
        .json(wrong)
        .await
        .assert_invalid(&["endpoint"]);

    assert_eq!(PushSubscription::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_name_that_points_inside_is_never_called(app: Application) -> laravel::Result<()> {
    let _model = NanoAgent::fake().reply("Done.").prevent_stray_prompts();
    let (user, nano) = nano(true).await?;
    let inside = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let endpoint = format!("https://localhost:{}/x", inside.local_addr()?.port());

    app.post("/settings/notifications/devices")
        .acting_as(&user)
        .json(browser(&endpoint))
        .await
        .assert_redirect();
    long_work(&app, &nano).await?;
    app.tick("send-notifications").await?;

    assert_eq!(PushMessage::query().first_or_fail().await?.attempts, 1);
    let called = tokio::time::timeout(Duration::from_millis(100), inside.accept()).await;
    assert!(called.is_err());

    Ok(())
}

#[laravel::test]
async fn people_only_reach_their_own_browsers(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let device = subscribe(&app, &user).await?;
    let url = format!("/settings/notifications/devices/{}", device.id);

    app.delete(&url).acting_as(&other).await.assert_not_found();
    app.get("/settings/general")
        .acting_as(&other)
        .await
        .assert_dont_see("Firefox on Linux");
    // The address is all it takes to reach the browser, so the page never has it...
    app.get("/settings/general")
        .acting_as(&user)
        .await
        .assert_see("Firefox on Linux")
        .assert_dont_see("push.test")
        .assert_dont_see(AUTH);

    app.delete(&url).acting_as(&user).await.assert_redirect();
    assert_eq!(PushSubscription::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn logging_out_ends_the_notifications_in_that_browser(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let elsewhere = browser("https://push.test/send/phone");
    app.post("/settings/notifications/devices")
        .acting_as(&user)
        .json(elsewhere)
        .await
        .assert_redirect();
    let here = app
        .post("/settings/notifications/devices")
        .acting_as(&user)
        .json(browser(ENDPOINT))
        .await;

    app.post("/logout")
        .acting_as(&user)
        .with_cookies_from(&here)
        .await
        .assert_redirect();

    let left = PushSubscription::query().pluck(PushSubscription::endpoint).await?;
    assert_eq!(left, ["https://push.test/send/phone"]);

    Ok(())
}

async fn routine(app: &Application, user: &User, nano: &Nano, to_telegram: bool) -> laravel::Result<Routine> {
    app.post(format!("/nanos/{}/routines", nano.id))
        .acting_as(user)
        .json(json!({
            "name": "News", "instruction": "Summarise the news.", "when": { "kind": "manual" },
            "to_telegram": to_telegram,
        }))
        .await
        .assert_redirect();

    Ok(routines::of(nano.id).await?.pop().expect("a routine"))
}

#[laravel::test]
async fn a_routine_can_report_to_telegram(app: Application) -> laravel::Result<()> {
    let _model = NanoAgent::fake()
        .script([
            Reply::call(
                "make_page",
                json!({ "title": "Rain", "blocks": [{ "kind": "text", "text": "Wet" }] }),
            ),
            Reply::text("**Rain** today."),
        ])
        .reply("Sun today.")
        .prevent_stray_prompts();
    let (user, nano) = nano(true).await?;
    subscribe(&app, &user).await?;
    create!(TelegramAccount {
        user_id: user.id,
        telegram_id: 7001_i64,
        name: "@ada_l",
        nano_id: Some(nano.id),
        notices: false,
    })
    .await?;

    routine_runs::start(&routine(&app, &user, &nano, true).await?).await?;
    settle(&nano).await?;

    let sent = TelegramOutgoing::query().get().await?;
    let texts: Vec<_> = sent
        .iter()
        .map(|sent| serde_json::from_str::<Value>(&sent.body).expect("JSON")["text"].clone())
        .collect();
    assert_eq!(texts[0], "Ada: News\nRain today.");
    let page = texts[1].as_str().expect("a text");
    assert!(page.starts_with("http") && page.ends_with("/pages/1\n“Rain”"), "{page}");
    assert_eq!(texts.len(), 2);
    assert_eq!(queued().await?[0]["body"], json!("A routine has something for you."));

    TelegramOutgoing::query().delete().await?;
    routine_runs::start(&routine(&app, &user, &nano, false).await?).await?;
    settle(&nano).await?;
    assert_eq!(TelegramOutgoing::query().count().await?, 0);

    Ok(())
}

fn asks(nano: &Nano, request: &str) -> Reply {
    Reply::call("ask_nano", json!({ "id": nano.id, "request": request }))
}

/// Do something that takes a while, and wait until all of these nanos are done with what it led to.
async fn long(
    app: &Application,
    nanos: &[&Nano],
    begin: impl AsyncFnOnce() -> laravel::Result<()>,
) -> laravel::Result<()> {
    let runner = laravel::resolve::<Runner>().await?;
    let held: Vec<_> = nanos.iter().map(|nano| runner.reserve(nano.id)).collect();
    begin().await?;
    app.travel(2.minutes());
    drop(held);

    for nano in nanos {
        runs::start(nano).await?;
    }

    for _ in 0..6000 {
        for nano in nanos {
            settle(nano).await?;
        }

        if runs::unfinished(nanos.iter().map(|nano| nano.id).collect())
            .await?
            .is_empty()
        {
            return Ok(());
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("the nanos never finished");
}

async fn show_words(mut user: User) -> laravel::Result<User> {
    update!(user {
        private_notifications: false
    })
    .await?;

    Ok(user)
}

#[laravel::test]
async fn delegated_work_is_told_once_when_all_of_it_is_done(app: Application) -> laravel::Result<()> {
    let (user, ada) = nano(true).await?;
    let user = show_words(user).await?;
    let bo = another(&user, "Bo").await?;
    subscribe(&app, &user).await?;
    let _model = NanoAgent::fake()
        .script([asks(&bo, "Count them"), Reply::text("I asked Bo.")])
        .reply("Twelve.")
        .reply("There are twelve.")
        .prevent_stray_prompts();

    long(&app, &[&ada, &bo], async || {
        runs::enqueue(&ada, owner(&ada).await?, Trigger::Message, "How many are there?").await?;

        Ok(())
    })
    .await?;

    let told = queued().await?;
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0]["title"], json!("Ada: done"));
    assert_eq!(told[0]["body"], json!("There are twelve."));

    Ok(())
}

#[laravel::test]
async fn a_routine_reports_once_what_it_asked_for_is_there(app: Application) -> laravel::Result<()> {
    let (user, ada) = nano(true).await?;
    let bo = another(&user, "Bo").await?;
    let _model = NanoAgent::fake()
        .script([asks(&bo, "Read the news"), Reply::text("I asked Bo.")])
        .reply("Rain.")
        .reply("It will rain.")
        .prevent_stray_prompts();
    create!(TelegramAccount {
        user_id: user.id,
        telegram_id: 7001_i64,
        name: "@ada_l",
        nano_id: Some(ada.id),
        notices: true,
    })
    .await?;
    let routine = routine(&app, &user, &ada, true).await?;

    long(&app, &[&ada, &bo], async || {
        routine_runs::start(&routine).await.map(drop)
    })
    .await?;

    let sent = TelegramOutgoing::query().get().await?;
    assert_eq!(sent.len(), 1);
    let body: Value = serde_json::from_str(&sent[0].body)?;
    assert_eq!(body["text"], json!("Ada: News\nIt will rain."));

    Ok(())
}

#[laravel::test]
async fn a_group_is_told_once_when_everyone_is_done(app: Application) -> laravel::Result<()> {
    let (user, ada) = nano(true).await?;
    let user = show_words(user).await?;
    let bo = another(&user, "Bo").await?;
    subscribe(&app, &user).await?;
    let group = groups::start(space_of(&user), &user, "Launch", &[ada.id, bo.id])
        .await?
        .expect("a group");
    let say = async || {
        groups::post(&group, &user, "Who can do it?", &[]).await?.expect("sent");

        Ok(())
    };

    // Whoever is last, a nano with nothing to add isn't what it came to...
    for replies in [["I can.", "NO_RESPONSE"], ["NO_RESPONSE", "I can."]] {
        let _model = NanoAgent::fake().reply(replies[0]).reply(replies[1]);
        long(&app, &[&ada, &bo], say).await?;

        let told = queued().await?;
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(
            told[0]["title"].as_str().expect("text").ends_with(" in Launch: done"),
            "{told:?}"
        );
        assert_eq!(told[0]["body"], json!("I can."));
        assert_eq!(told[0]["url"], json!(format!("/groups/{}", group.id)));
        PushMessage::query().delete().await?;
    }

    // Nobody hears that nobody said anything, or about a group that's open in front of them...
    let _model = NanoAgent::fake().reply("NO_RESPONSE").reply("NO_RESPONSE");
    long(&app, &[&ada, &bo], say).await?;
    assert!(queued().await?.is_empty());

    let _watching = laravel::resolve::<Watchers>()
        .await?
        .watch(&user, ChatId::Group(group.id));
    let _model = NanoAgent::fake().reply("One.").reply("Two.");
    long(&app, &[&ada, &bo], say).await?;
    assert!(queued().await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn nanos_that_talk_in_a_group_are_told_about_once(app: Application) -> laravel::Result<()> {
    let (user, ada) = nano(true).await?;
    let user = show_words(user).await?;
    let bo = another(&user, "Bo").await?;
    subscribe(&app, &user).await?;
    let group = groups::start(space_of(&user), &user, "Launch", &[ada.id, bo.id])
        .await?
        .expect("a group");
    let _model = NanoAgent::fake().reply("Can you, @Bo?").reply("I can.");

    long(&app, &[&ada, &bo], async || {
        groups::post(&group, &user, "@Ada who can?", &[ada.id])
            .await?
            .expect("sent");

        Ok(())
    })
    .await?;

    let told = queued().await?;
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0]["body"], json!("I can."));

    Ok(())
}

#[laravel::test]
async fn a_question_in_a_group_leads_to_where_it_is_answered(app: Application) -> laravel::Result<()> {
    let _model = NanoAgent::fake().script([Reply::call("run_command", json!({ "command": "ls" }))]);
    let (user, ada) = nano(false).await?;
    let user = show_words(user).await?;
    let bo = another(&user, "Bo").await?;
    subscribe(&app, &user).await?;
    let group = groups::start(space_of(&user), &user, "Launch", &[ada.id, bo.id])
        .await?
        .expect("a group");

    // Its own chat is open, but that isn't where it asks...
    let _watching = laravel::resolve::<Watchers>().await?.watch(&user, ChatId::Nano(ada.id));
    groups::post(&group, &user, "@Ada look around", &[ada.id])
        .await?
        .expect("sent");
    settle(&ada).await?;

    let told = queued().await?;
    assert_eq!(told.len(), 1);
    assert_eq!(told[0]["title"], json!("Ada in Launch: needs your answer"));
    assert_eq!(told[0]["body"], json!("Run a command"));
    let card = Run::query()
        .filter(Run::nano_id.eq(ada.id))
        .value(Run::waits_in)
        .await?
        .flatten()
        .expect("a card");
    assert_eq!(told[0]["url"], json!(format!("/approvals?card={card}")));
    // A newer one about the same chat takes its place...
    assert_eq!(told[0]["tag"], json!(format!("asked/groups/{}", group.id)));

    Ok(())
}

#[laravel::test]
async fn whoever_has_their_approvals_open_needs_no_notification(app: Application) -> laravel::Result<()> {
    let _model = NanoAgent::fake()
        .script([Reply::call("run_command", json!({ "command": "ls" }))])
        .script([Reply::call("run_command", json!({ "command": "ls" }))]);
    let (user, ada) = nano(false).await?;
    let bo = Nano::factory().of(&user).create().await?;
    open_conversation(&bo).await?;
    subscribe(&app, &user).await?;

    let watching = laravel::resolve::<Watchers>().await?.watch(&user, Looking::Approvals);
    runs::enqueue(&ada, &user, Trigger::Message, "Look around").await?;
    settle(&ada).await?;
    assert!(queued().await?.is_empty());

    drop(watching);
    runs::enqueue(&bo, &user, Trigger::Message, "Look around").await?;
    settle(&bo).await?;
    assert_eq!(queued().await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn how_a_subagent_ends_is_not_told_as_the_nanos_answer(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(true).await?;
    subscribe(&app, &user).await?;
    app.put("/settings/notifications")
        .acting_as(&user)
        .json(json!({ "private": false }))
        .await
        .assert_redirect();

    let mut told = Vec::new();

    for fails in [true, false] {
        let conversation_id = laravel::str::uuid7().to_string();
        open_conversation(&Nano {
            conversation_id: conversation_id.clone(),
            ..nano.clone()
        })
        .await?;
        let subagent = create!(Subagent {
            nano_id: nano.id,
            user_id: nano.creator_id,
            conversation_id: conversation_id,
            name: "Research",
        })
        .await?;
        let chain = laravel::str::uuid7().to_string();
        let long_ago = laravel::now().timestamp() - laravel::time::SignedDuration::from_mins(30);
        let mut own = create!(Run {
            nano: &nano,
            user_id: nano.creator_id,
            trigger: Trigger::Message,
            status: RunStatus::Completed,
            prompt: "Look into it",
            prompt_saved: true,
            chain: chain.as_str(),
            attempts: 1_u32,
        })
        .await?;
        update!(own { created_at: long_ago }).await?;
        create!(Run {
            nano: &nano,
            user_id: nano.creator_id,
            subagent_id: subagent.id,
            trigger: Trigger::Recovery,
            status: RunStatus::Queued,
            prompt: "Research",
            prompt_saved: false,
            chain: chain.as_str(),
            attempts: 0_u32,
        })
        .await?;
        let _model = if fails {
            NanoAgent::fake().prevent_stray_prompts()
        } else {
            NanoAgent::fake().reply("What it found.").prevent_stray_prompts()
        };
        runs::start(&nano).await?;
        settle(&nano).await?;
        told.extend(
            queued()
                .await?
                .into_iter()
                .map(|notice| (fails, notice["title"].clone(), notice["body"].clone())),
        );
        PushMessage::query().delete().await?;
    }

    assert_eq!(told, []);

    Ok(())
}

#[laravel::test]
async fn a_routine_is_done_when_its_last_subagent_is(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(true).await?;
    let user = show_words(user).await?;
    subscribe(&app, &user).await?;
    app.post(format!("/nanos/{}/routines", nano.id))
        .acting_as(&user)
        .json(json!({ "name": "Orders", "instruction": "Look at the orders.", "when": { "kind": "manual" } }))
        .await
        .assert_redirect();
    let routine = routines::of(nano.id).await?.remove(0);
    let start = Reply::call("start_subagent", json!({ "name": "Research", "task": "Look" }));
    let _model = NanoAgent::fake()
        .script([start, Reply::text("On it.")])
        .reply("Two are late.")
        .reply("Two orders are late.")
        .prevent_stray_prompts();

    let held = laravel::resolve::<Runner>().await?.reserve(nano.id);
    routine_runs::start(&routine).await?;
    app.travel(2.minutes());
    drop(held);
    runs::start(&nano).await?;
    settle(&nano).await?;

    // Once, and with what came of it...
    let told = queued().await?;
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(told[0]["body"], json!("Two orders are late."));

    Ok(())
}
