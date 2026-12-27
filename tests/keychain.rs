use app::actions::approvals::{self, Gate};
use app::actions::nanos::open_conversation;
use app::actions::{chats, keychain, runs};
use app::ai::NanoAgent;
use app::models::{ApprovalMode, Effect, Nano, RuleKind, Run, RunStatus, SavedLogin, Trigger, User};
use app::services::sandbox::{Browser, Page, Sandbox, ScreenOf, Secret};
use app::testing::{owner, settle};
use laravel::ai::{self, Agent, Reply};
use laravel::crypt::{decrypt_string, encrypt_string};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;

const PASSWORD: &str = "hunter2 & more";
/// The one in RFC 6238.
const CODE_KEY: &str = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";

async fn nano(mode: ApprovalMode) -> laravel::Result<(User, Nano)> {
    let mut user = User::factory().create().await?;
    update!(user { approval_mode: mode }).await?;
    let nano = Nano::factory().of(&user).create().await?;
    open_conversation(&nano).await?;

    Ok((user, nano))
}

async fn saved(user: &User, site: &str, asks: bool) -> laravel::Result<SavedLogin> {
    create!(SavedLogin {
        user_id: user.id,
        site: site,
        username: "ada",
        encrypted_password: encrypt_string(PASSWORD)?,
        encrypted_code_key: Some(encrypt_string(CODE_KEY)?),
        all_nanos: true,
        asks: asks,
    })
    .await
}

async fn say(nano: &Nano, message: &str) -> laravel::Result<()> {
    runs::enqueue(nano, owner(nano).await?, Trigger::Message, message).await?;

    settle(nano).await
}

async fn chat(nano: &Nano) -> laravel::Result<Value> {
    Ok(serde_json::to_value(chats::load(nano, owner(nano).await?).await?)?)
}

async fn status(nano: &Nano) -> laravel::Result<RunStatus> {
    let run = Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .order_by(Run::id.desc())
        .first_or_fail()
        .await?;

    Ok(run.status)
}

fn sign_in(login: u64, site: &str) -> Reply {
    Reply::call(
        "sign_in",
        json!({
            "login": login,
            "site": site,
            "fields": [
                { "target": "e1", "label": "Username", "what": "username" },
                { "target": "e2", "label": "Password", "what": "password" },
            ],
        }),
    )
}

async fn answer(app: &Application, user: &User, nano: &Nano, approve: bool, always: bool) -> laravel::Result<()> {
    let chat = chat(nano).await?;
    let card = &chat["cards"][0];
    let calls: Vec<_> = card["questions"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|call| call["id"].clone())
        .collect();
    let given = json!({ "message_id": card["message_id"], "calls": calls, "approve": approve, "always": always });
    app.post(format!("/nanos/{}/approvals", nano.id))
        .acting_as(user)
        .json(&given)
        .await
        .assert_redirect();

    settle(nano).await
}

fn new_login() -> Value {
    json!({
        "site": "Example.com/login",
        "username": "ada",
        "password": PASSWORD,
        "code_key": CODE_KEY,
        "all_nanos": false,
        "nano_ids": [],
        "asks": true,
    })
}

#[laravel::test]
async fn a_login_is_saved_encrypted_and_never_comes_back(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(ApprovalMode::Ask).await?;
    let (_, stranger) = self::nano(ApprovalMode::Ask).await?;
    let mut given = new_login();
    given["nano_ids"] = json!([nano.id, stranger.id]);

    app.post("/settings/keychain")
        .acting_as(&user)
        .json(&given)
        .await
        .assert_redirect_to("/settings/keychain");

    let login = SavedLogin::query().first_or_fail().await?;
    assert_eq!((login.site.as_str(), login.asks), ("https://example.com", true));
    assert!(!login.encrypted_password.contains("hunter2"));
    assert_eq!(decrypt_string(&login.encrypted_password)?, PASSWORD);

    let page = app.get("/settings/keychain").acting_as(&user).await;
    let text = page.text();
    assert!(text.contains("example.com") && !text.contains("hunter2") && !text.contains(CODE_KEY));
    assert!(!text.contains("encrypted_"), "{text}");

    // Someone else's nano was left out...
    let cards = serde_json::to_value(keychain::cards(&user).await?)?;
    assert_eq!(cards[0]["site"], "https://example.com");
    assert_eq!(cards[0]["nano_ids"], json!([nano.id]));
    assert_eq!(cards[0]["has_code_key"], true);

    Ok(())
}

#[laravel::test]
async fn what_makes_no_sense_is_not_saved(app: Application) -> laravel::Result<()> {
    let (user, _) = nano(ApprovalMode::Ask).await?;

    for (field, value) in [
        ("site", json!("file:///etc/passwd")),
        ("site", json!("https://ada:secret@example.com")),
        ("password", json!("")),
        ("code_key", json!("123456")),
    ] {
        let mut given = new_login();
        given[field] = value;
        app.post("/settings/keychain")
            .acting_as(&user)
            .json(&given)
            .await
            .assert_status(422);
    }

    assert_eq!(SavedLogin::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn another_site_needs_the_password_again(app: Application) -> laravel::Result<()> {
    let (user, _) = nano(ApprovalMode::Ask).await?;
    let login = saved(&user, "https://example.com", true).await?;
    let change = async |given: Value| {
        app.put(format!("/settings/keychain/{}", login.id))
            .acting_as(&user)
            .json(&given)
            .await
    };
    let mut given = new_login();
    given["without_codes"] = json!(false);
    given["password"] = Value::Null;
    given["code_key"] = Value::Null;

    // The same site keeps what's saved...
    given["username"] = json!("grace");
    change(given.clone()).await.assert_redirect();
    let kept = SavedLogin::find_or_fail(login.id).await?;
    assert_eq!(kept.username, "grace");
    assert_eq!(decrypt_string(&kept.encrypted_password)?, PASSWORD);
    assert!(kept.encrypted_code_key.is_some());

    given["site"] = json!("https://evil.test");
    change(given.clone()).await.assert_status(422);
    assert_eq!(SavedLogin::find_or_fail(login.id).await?.site, "https://example.com");

    given["password"] = json!("another");
    change(given).await.assert_redirect();
    let moved = SavedLogin::find_or_fail(login.id).await?;
    assert_eq!(moved.site, "https://evil.test");
    assert_eq!(decrypt_string(&moved.encrypted_password)?, "another");
    assert!(moved.encrypted_code_key.is_none());

    Ok(())
}

#[laravel::test]
async fn a_nano_signs_in_after_a_yes_and_never_sees_the_password(app: Application) -> laravel::Result<()> {
    for mode in [ApprovalMode::Ask, ApprovalMode::Auto, ApprovalMode::Never] {
        let sandbox = app.swap(Sandbox::fake_with_browser());
        let (user, nano) = nano(mode).await?;
        let login = saved(&user, "https://example.com", true).await?;
        // A page that repeats what was typed...
        sandbox.start_recording(&nano.sandbox, ScreenOf::Browser, None).await?;
        sandbox.show_page(Page {
            address: "https://example.com/?p=hunter2+%26+more".to_owned(),
            text: format!("Wrong password: {PASSWORD}"),
            ..Page::default()
        });
        let _fake = ai::fake()
            .script::<NanoAgent>([
                Reply::call("list_logins", json!({})),
                sign_in(login.id, "https://example.com/login"),
            ])
            .script::<NanoAgent>([Reply::text("Done.")])
            .prevent_stray_prompts();

        say(&nano, "Sign in").await?;
        assert_eq!(status(&nano).await?, RunStatus::Waiting, "{mode:?}");
        assert!(sandbox.typed_secrets().is_empty());
        assert_eq!(sandbox.recorded_screen(), Some(ScreenOf::Browser));
        let waiting = chat(&nano).await?;
        assert_eq!(
            waiting["cards"][0]["questions"][0]["login"],
            json!({ "site": "https://example.com", "username": "ada" })
        );

        answer(&app, &user, &nano, true, false).await?;
        assert_eq!(status(&nano).await?, RunStatus::Completed);
        // Nobody gets to see on a video what was typed...
        assert_eq!(sandbox.recorded_screen(), None);
        assert_eq!(
            sandbox.typed_secrets(),
            [
                (Secret::Username, "ada".to_owned()),
                (Secret::Password, PASSWORD.to_owned())
            ]
        );

        let after = chat(&nano).await?.to_string();
        assert!(after.contains("Wrong password: [hidden]"), "{after}");
        assert!(!after.contains("hunter2"), "{after}");
    }

    Ok(())
}

#[laravel::test]
async fn always_allow_only_covers_that_login(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano(ApprovalMode::Auto).await?;
    let login = saved(&user, "https://example.com", true).await?;
    let other = saved(&user, "https://example.com", true).await?;
    let _fake = ai::fake()
        .script::<NanoAgent>([sign_in(login.id, "https://example.com")])
        .script::<NanoAgent>([
            sign_in(login.id, "https://example.com"),
            sign_in(other.id, "https://example.com"),
        ])
        .prevent_stray_prompts();

    say(&nano, "Sign in").await?;
    assert_eq!(
        chat(&nano).await?["cards"][0]["offer"],
        json!({ "kind": "login", "value": "https://example.com" })
    );
    answer(&app, &user, &nano, true, true).await?;

    assert_eq!(sandbox.typed_secrets().len(), 4);
    assert_eq!(status(&nano).await?, RunStatus::Waiting);
    assert!(!SavedLogin::find_or_fail(login.id).await?.asks);
    assert!(SavedLogin::find_or_fail(other.id).await?.asks);
    assert!(approvals::rules(&user).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn a_login_is_refused_anywhere_else_and_to_anyone_else(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano(ApprovalMode::Never).await?;
    let (stranger, _) = self::nano(ApprovalMode::Never).await?;
    let here = saved(&user, "https://example.com", false).await?;
    let theirs = saved(&stranger, "https://example.com", false).await?;
    let _fake = ai::fake()
        .script::<NanoAgent>([sign_in(here.id, "https://evil.test")])
        .script::<NanoAgent>([sign_in(theirs.id, "https://example.com")])
        .script::<NanoAgent>([Reply::text("I can't.")])
        .prevent_stray_prompts();

    say(&nano, "Sign in").await?;

    let chat = chat(&nano).await?.to_string();
    assert_eq!(status(&nano).await?, RunStatus::Completed, "{chat}");
    assert!(sandbox.typed_secrets().is_empty());
    assert_eq!(chat.matches("You have no login with that number").count(), 2, "{chat}");

    Ok(())
}

#[laravel::test]
async fn nothing_is_typed_where_commands_can_read_the_browser(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    sandbox.expose_browser();
    let (user, nano) = nano(ApprovalMode::Never).await?;
    let login = saved(&user, "https://example.com", false).await?;
    let _fake = ai::fake()
        .script::<NanoAgent>([sign_in(login.id, "https://example.com"), Reply::text("I can't.")])
        .prevent_stray_prompts();

    say(&nano, "Sign in").await?;

    assert_eq!(status(&nano).await?, RunStatus::Completed);
    assert!(sandbox.typed_secrets().is_empty());
    assert!(chat(&nano).await?.to_string().contains("older image"));

    Ok(())
}

#[laravel::test]
async fn only_the_nanos_someone_chose_hear_of_a_login(_app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(ApprovalMode::Never).await?;
    let other = Nano::factory().of(&user).create().await?;
    let login = saved(&user, "https://example.com", true).await?;
    SavedLogin::query()
        .filter(SavedLogin::id.eq(login.id))
        .update()
        .all_nanos(false)
        .await?;
    login.nanos().sync(&[nano.id]).await?;

    assert_eq!(keychain::usable(&nano, (&user).into()).await?.len(), 1);
    assert!(keychain::usable(&other, (&user).into()).await?.is_empty());

    let has_tool = |agent: NanoAgent| agent.tools().as_slice().iter().any(|tool| tool.name() == "sign_in");
    let agent = || NanoAgent::new(nano.clone(), Gate::new(&user), Browser::Ready);
    assert!(!has_tool(agent()));
    assert!(has_tool(agent().with_logins(true)));
    assert!(!has_tool(agent().with_logins(true).as_subagent(Some(1))));
    assert!(!has_tool(agent().with_logins(true).looking_back(true)));

    // Without one, it can ask...
    let can_ask = |agent: NanoAgent| {
        agent
            .tools()
            .as_slice()
            .iter()
            .any(|tool| tool.name() == "request_login")
    };
    assert!(can_ask(agent()));
    assert!(!can_ask(agent().as_subagent(Some(1))));
    assert!(!can_ask(agent().looking_back(true)));

    Ok(())
}

#[laravel::test]
async fn a_rule_can_block_every_login(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano(ApprovalMode::Never).await?;
    let login = saved(&user, "https://example.com", false).await?;
    approvals::set_rule(&user, RuleKind::Tool, "sign_in", Effect::Block).await?;
    let _fake = ai::fake()
        .script::<NanoAgent>([sign_in(login.id, "https://example.com")])
        .script::<NanoAgent>([Reply::text("I can't.")])
        .prevent_stray_prompts();

    say(&nano, "Sign in").await?;

    assert_eq!(status(&nano).await?, RunStatus::Completed);
    assert!(sandbox.typed_secrets().is_empty());
    assert!(chat(&nano).await?.to_string().contains("blocked this tool"));

    Ok(())
}

#[laravel::test]
async fn deleting_a_login_takes_it_from_every_nano(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(ApprovalMode::Ask).await?;
    let login = saved(&user, "https://example.com", true).await?;
    login.nanos().sync(&[nano.id]).await?;

    app.delete(format!("/settings/keychain/{}", login.id))
        .acting_as(&user)
        .await
        .assert_redirect();

    assert_eq!(SavedLogin::query().count().await?, 0);
    assert_eq!(laravel::db::table("nano_saved_login").count().await?, 0);

    Ok(())
}

fn request_login(site: &str) -> Reply {
    Reply::call("request_login", json!({ "site": site }))
}

/// What the form on the card sends.
async fn filled_in(nano: &Nano) -> laravel::Result<Value> {
    let card = chat(nano).await?["cards"][0].clone();

    Ok(json!({
        "message_id": card["message_id"],
        "calls": [card["questions"][0]["id"]],
        "site": card["questions"][0]["login"]["site"],
        "username": "ada",
        "password": PASSWORD,
        "asks": true,
    }))
}

async fn give(app: &Application, user: &User, nano: &Nano, given: &Value) -> laravel::Result<TestResponse> {
    let response = app
        .post(format!("/nanos/{}/logins", nano.id))
        .acting_as(user)
        .json(given)
        .await;
    settle(nano).await?;

    Ok(response)
}

#[laravel::test]
async fn a_nano_asks_for_a_login_and_goes_on_with_it(app: Application) -> laravel::Result<()> {
    for mode in [ApprovalMode::Ask, ApprovalMode::Auto, ApprovalMode::Never] {
        let sandbox = app.swap(Sandbox::fake_with_browser());
        let (user, nano) = nano(mode).await?;
        let other = Nano::factory().of(&user).create().await?;
        sandbox.show_page(Page {
            address: "https://example.com/login".to_owned(),
            ..Page::default()
        });
        // The next one to be saved...
        let id = SavedLogin::query().max(SavedLogin::id).await?.unwrap_or(0) + 1;
        let _fake = ai::fake()
            .script::<NanoAgent>([request_login("https://example.com/login?next=a")])
            .script::<NanoAgent>([sign_in(id, "https://example.com"), Reply::text("I'm in.")])
            .script::<NanoAgent>([sign_in(id, "https://example.com")])
            .prevent_stray_prompts();

        say(&nano, "Get my statement").await?;
        assert_eq!(status(&nano).await?, RunStatus::Waiting, "{mode:?}");
        let question = chat(&nano).await?["cards"][0]["questions"][0].clone();
        assert_eq!(
            question["login"],
            json!({ "site": "https://example.com", "username": "" })
        );

        give(&app, &user, &nano, &filled_in(&nano).await?)
            .await?
            .assert_redirect();
        assert_eq!(status(&nano).await?, RunStatus::Completed, "{mode:?}");
        assert_eq!(sandbox.typed_secrets().len(), 2);

        // Only for the nano that asked...
        let login = SavedLogin::find_or_fail(id).await?;
        assert_eq!(
            (login.site.as_str(), login.asks, login.all_nanos),
            ("https://example.com", true, false)
        );
        assert_eq!(decrypt_string(&login.encrypted_password)?, PASSWORD);
        assert_eq!(keychain::usable(&nano, (&user).into()).await?.len(), 1);
        assert!(keychain::usable(&other, (&user).into()).await?.is_empty());
        assert!(!chat(&nano).await?.to_string().contains("hunter2"));

        // That yes was for this request...
        say(&nano, "And the one before").await?;
        assert_eq!(status(&nano).await?, RunStatus::Waiting, "{mode:?}");
        assert_eq!(sandbox.typed_secrets().len(), 2);
    }

    Ok(())
}

#[laravel::test]
async fn a_login_from_a_card_is_only_for_its_site_and_person(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake_with_browser());
    let (user, nano) = nano(ApprovalMode::Ask).await?;
    let (stranger, _) = self::nano(ApprovalMode::Ask).await?;
    let theirs = saved(&stranger, "https://example.com", false).await?;
    let elsewhere = saved(&user, "https://other.test", false).await?;
    let _fake = ai::fake()
        .script::<NanoAgent>([request_login("https://example.com")])
        .prevent_stray_prompts();
    say(&nano, "Sign in").await?;
    let given = filled_in(&nano).await?;

    for (field, value, status) in [
        ("site", json!("https://evil.test"), 422),
        ("password", Value::Null, 422),
        ("calls", json!(["another"]), 409),
        ("message_id", json!(1_000_000), 409),
        ("login", json!(theirs.id), 409),
        ("login", json!(elsewhere.id), 409),
    ] {
        let mut wrong = given.clone();
        wrong[field] = value;
        give(&app, &user, &nano, &wrong).await?.assert_status(status);
    }

    give(&app, &stranger, &nano, &given).await?.assert_status(404);

    // Nothing is left of any of them...
    assert_eq!(SavedLogin::query().count().await?, 2);
    assert_eq!(status(&nano).await?, RunStatus::Waiting);

    Ok(())
}

#[laravel::test]
async fn a_card_offers_what_is_saved_and_a_new_password_replaces_the_old(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    sandbox.show_page(Page {
        address: "https://example.com/login".to_owned(),
        ..Page::default()
    });
    let (user, nano) = nano(ApprovalMode::Never).await?;
    let mut login = saved(&user, "https://example.com", true).await?;
    update!(login { all_nanos: false }).await?;
    let _fake = ai::fake()
        .script::<NanoAgent>([request_login("https://example.com")])
        .script::<NanoAgent>([sign_in(login.id, "https://example.com"), Reply::text("Wrong password.")])
        .script::<NanoAgent>([request_login("https://example.com")])
        .script::<NanoAgent>([Reply::text("Thanks.")])
        .prevent_stray_prompts();

    say(&nano, "Sign in").await?;
    let question = chat(&nano).await?["cards"][0]["questions"][0].clone();
    assert_eq!(question["other_logins"], json!([{ "id": login.id, "username": "ada" }]));

    let mut given = filled_in(&nano).await?;
    given["login"] = json!(login.id);
    given["password"] = Value::Null;
    give(&app, &user, &nano, &given).await?.assert_redirect();
    assert_eq!(status(&nano).await?, RunStatus::Completed);
    assert_eq!(sandbox.typed_secrets().len(), 2);

    say(&nano, "Try again").await?;
    let mut given = filled_in(&nano).await?;
    given["password"] = json!("a new one");
    give(&app, &user, &nano, &given).await?.assert_redirect();

    let kept = SavedLogin::query().first_or_fail().await?;
    assert_eq!(SavedLogin::query().count().await?, 1);
    assert_eq!(decrypt_string(&kept.encrypted_password)?, "a new one");
    assert!(kept.encrypted_code_key.is_some());

    Ok(())
}

#[laravel::test]
async fn someone_can_sign_in_themselves_or_say_no_to_a_login(app: Application) -> laravel::Result<()> {
    for (approve, says) in [(true, "gave you no login"), (false, "Your owner said no")] {
        app.swap(Sandbox::fake_with_browser());
        let (user, nano) = nano(ApprovalMode::Never).await?;
        let _fake = ai::fake()
            .script::<NanoAgent>([request_login("https://example.com")])
            .script::<NanoAgent>([Reply::text("OK.")])
            .prevent_stray_prompts();

        say(&nano, "Sign in").await?;
        answer(&app, &user, &nano, approve, false).await?;

        assert_eq!(status(&nano).await?, RunStatus::Completed);
        assert!(chat(&nano).await?.to_string().contains(says), "{says}");
        assert_eq!(SavedLogin::query().count().await?, 0);
    }

    Ok(())
}

#[laravel::test]
async fn nobody_enters_a_login_that_could_never_be_typed(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    sandbox.expose_browser();
    let (_, nano) = nano(ApprovalMode::Never).await?;
    let _fake = ai::fake()
        .script::<NanoAgent>([request_login("https://example.com")])
        .script::<NanoAgent>([Reply::text("I can't.")])
        .prevent_stray_prompts();

    say(&nano, "Sign in").await?;

    assert_eq!(status(&nano).await?, RunStatus::Completed);
    assert!(chat(&nano).await?.to_string().contains("older image"));

    Ok(())
}
