//! The log of who did what, and who may read which part of it.

use app::actions::audit;
use app::actions::audit::calls::{self, ONLY_LOOK};
use app::actions::nanos::{self, open_conversation};
use app::actions::{approvals, groups, members, runs, tasks};
use app::ai::{NanoAgent, Reviewer};
use app::models::{
    About, ApprovalMode, Area, AuditEntry, Decision, Did, Effect, KeptFor, Nano, Page, Role, RuleKind, SpaceMember,
    TaskStatus, Trigger, User,
};
use app::services::approvals::{Site, tools};
use app::services::sandbox::Sandbox;
use app::testing::{is_logged, join, settle};
use laravel::ai::{self, Agent, Reply};
use laravel::db::Json;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::Value;

const PASS: &str = r#"{"decision":"pass","reason":"Fine."}"#;

/// Whoever runs the install, and two people in one space. Ann owns it, and Ben hired its nano.
struct Home {
    app: Application,
    installer: User,
    ann: User,
    ben: User,
    nano: Nano,
}

impl Home {
    async fn new(app: Application) -> laravel::Result<Self> {
        app.swap(Sandbox::fake());
        let installer = person("Ina", ApprovalMode::Auto).await?;
        let ann = person("Ann", ApprovalMode::Auto).await?;
        let mut ben = person("Ben", ApprovalMode::Ask).await?;
        let (ben_id, space_id) = (ben.id, app::testing::space_of(&ann));
        join(&ben, space_id).await?;
        update!(ben {
            space_id: Some(space_id)
        })
        .await?;
        let nano = Nano::factory()
            .state(move |nano, _| nano.creator_id(ben_id).space_id(space_id).name("Otto"))
            .create()
            .await?;
        open_conversation(&nano).await?;

        Ok(Self {
            app,
            installer,
            ann,
            ben,
            nano,
        })
    }

    /// The log as the page has it, for one part of it and any filter.
    async fn log(&self, person: &User, query: &str) -> Value {
        let page = self
            .app
            .get(format!("/settings/activity?{query}"))
            .acting_as(person)
            .await;

        page.assert_ok().assert_inertia().prop("log").cloned().expect("the log")
    }

    async fn lines(&self, person: &User, query: &str) -> Vec<String> {
        let log = self.log(person, query).await;
        let entries = log["entries"].as_array().cloned().expect("a list");

        entries
            .iter()
            .map(|entry| entry["text"].as_str().expect("words").to_owned())
            .collect()
    }

    async fn say(&self, person: &User, message: &str) -> laravel::Result<()> {
        runs::enqueue(&self.nano, person, Trigger::Message, message).await?;

        settle(&self.nano).await
    }

    /// Answer the card that's waiting for someone.
    async fn answer(&self, person: &User, approve: bool) -> laravel::Result<()> {
        let page = self.app.get("/approvals").acting_as(person).await;
        let card = page
            .assert_ok()
            .assert_inertia()
            .prop("approvals")
            .cloned()
            .expect("cards")[0]["card"]
            .clone();
        let calls: Vec<_> = card["questions"]
            .as_array()
            .expect("calls")
            .iter()
            .map(|call| call["id"].clone())
            .collect();
        self.app
            .post(format!("/nanos/{}/approvals", self.nano.id))
            .acting_as(person)
            .json(json!({ "message_id": card["message_id"], "calls": calls, "approve": approve, "always": false }))
            .await
            .assert_redirect();

        settle(&self.nano).await
    }
}

async fn person(name: &str, mode: ApprovalMode) -> laravel::Result<User> {
    let name = name.to_owned();
    let mut person = User::factory()
        .state(move |person, _| person.name(name.clone()))
        .create()
        .await?;
    update!(person {
        approval_mode: mode,
        approval_model_name: app::ai::chosen_model::server_model(),
    })
    .await?;

    Ok(person)
}

fn command(command: &str) -> Reply {
    Reply::call("run_command", json!({ "command": command }))
}

async fn newest() -> laravel::Result<AuditEntry> {
    AuditEntry::query()
        .order_by(AuditEntry::id.desc())
        .first_or_fail()
        .await
}

#[laravel::test]
async fn a_call_says_who_let_it_happen(app: Application) -> laravel::Result<()> {
    let mut home = Home::new(app).await?;
    let decision = async || newest().await.map(|entry| entry.decision);

    let fake = NanoAgent::fake().script([command("ls"), Reply::text("OK.")]);
    home.say(&home.ben, "Look").await?;
    assert!(!is_logged(Did::UsedTool).await?, "it's still waiting");
    home.answer(&home.ben, true).await?;
    assert_eq!(decision().await?, Some(Decision::Person));
    drop(fake);

    let fake = NanoAgent::fake().script([command("ls"), Reply::text("OK.")]);
    home.say(&home.ben, "Look").await?;
    home.answer(&home.ben, false).await?;
    assert_eq!(decision().await?, Some(Decision::PersonRefused));
    drop(fake);

    approvals::set_rule(&home.ben, RuleKind::Tool, "run_command", Effect::Allow).await?;
    let fake = NanoAgent::fake().script([command("ls"), Reply::text("OK.")]);
    home.say(&home.ben, "Look").await?;
    assert_eq!(decision().await?, Some(Decision::Rule));
    drop(fake);

    approvals::set_rule(&home.ben, RuleKind::Tool, "run_command", Effect::Block).await?;
    let fake = NanoAgent::fake().script([command("ls"), Reply::text("OK.")]);
    home.say(&home.ben, "Look").await?;
    assert_eq!(decision().await?, Some(Decision::RuleRefused));
    drop(fake);

    approvals::set_rule(&home.ben, RuleKind::Tool, "run_command", Effect::Ask).await?;
    app::models::ApprovalRule::query().delete().await?;
    let ben = &mut home.ben;
    update!(ben {
        approval_mode: ApprovalMode::Never
    })
    .await?;
    let fake = NanoAgent::fake().script([command("ls"), Reply::text("OK.")]);
    home.say(&home.ben, "Look").await?;
    assert_eq!(decision().await?, Some(Decision::NeverAsk));
    drop(fake);

    // Ann is on Auto...
    let _fake = ai::fake()
        .script::<NanoAgent>([command("ls")])
        .script::<Reviewer>([Reply::text(PASS)])
        .script::<NanoAgent>([Reply::text("OK.")]);
    home.say(&home.ann, "Look").await?;
    assert_eq!(decision().await?, Some(Decision::Model));

    Ok(())
}

#[laravel::test]
async fn looking_at_something_is_only_in_it_when_it_was_refused(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let look = || Reply::call("list_files", json!({ "folder": "" }));

    let fake = NanoAgent::fake().script([look(), Reply::text("OK.")]);
    home.say(&home.ben, "Look").await?;
    assert!(!is_logged(Did::UsedTool).await?);
    drop(fake);

    approvals::set_rule(&home.ben, RuleKind::Tool, "list_files", Effect::Block).await?;
    let _fake = NanoAgent::fake().script([look(), Reply::text("OK.")]);
    home.say(&home.ben, "Look").await?;
    assert_eq!(
        home.lines(&home.ben, "").await,
        ["Otto wanted to look through its files"]
    );

    Ok(())
}

#[laravel::test]
async fn nothing_anyone_wrote_gets_in(app: Application) -> laravel::Result<()> {
    let mut home = Home::new(app).await?;
    let ben = &mut home.ben;
    update!(ben {
        approval_mode: ApprovalMode::Never
    })
    .await?;
    let page = create!(Page {
        nano: &home.nano,
        title: "CANARY",
        revision: 1,
        preview: Json(Vec::new()),
        saved_at: laravel::now().timestamp(),
    })
    .await?;
    let task = tasks::add(home.nano.space_id, &home.ben, "CANARY", TaskStatus::Todo, None, None)
        .await?
        .expect("a task");
    let group = groups::start(home.nano.space_id, &home.ben, "CANARY", &[home.nano.id]).await?;
    assert!(group.is_ok());
    let site = "https://ann:CANARY@news.example.com/CANARY?key=CANARY#CANARY";
    let calls = vec![
        ("run_command".to_owned(), json!({ "command": "echo CANARY" })),
        (
            "write_file".to_owned(),
            json!({ "path": "CANARY.txt", "content": "CANARY" }),
        ),
        ("fetch_page".to_owned(), json!({ "address": site })),
        ("open_page".to_owned(), json!({ "address": site })),
        ("web_search".to_owned(), json!({ "query": "CANARY" })),
        ("remember".to_owned(), json!({ "fact": "CANARY" })),
        ("add_task".to_owned(), json!({ "title": "CANARY" })),
        (
            "comment_on_task".to_owned(),
            json!({ "task": task.number, "current_title": "CANARY", "text": "CANARY" }),
        ),
        (
            "change_artifact".to_owned(),
            json!({ "id": page.id, "revision": 1, "title": "CANARY" }),
        ),
    ];
    let _fake = NanoAgent::fake().script([Reply::calls(calls), Reply::text("CANARY")]);
    home.say(&home.ben, "CANARY").await?;

    let entries = AuditEntry::query().get().await?;
    assert!(entries.len() >= 8, "{entries:?}");

    for entry in &entries {
        assert!(!format!("{entry:?}").contains("CANARY"), "{entry:?}");
    }

    let sites: Vec<_> = entries.iter().filter_map(|entry| entry.site.as_deref()).collect();
    assert!(sites.contains(&"news.example.com"), "{sites:?}");

    Ok(())
}

#[test]
fn a_site_that_may_hold_a_key_is_left_out() {
    let kept = |address: &str| {
        let site = Site::of(address).expect("a site");

        calls::plain_site(&site)
    };

    assert_eq!(
        kept("https://news.example.com/a?b=c").as_deref(),
        Some("news.example.com")
    );
    for key in [
        "x7f3k29q8dm2lz",
        "qwkjzhxvbnmr",
        "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    ] {
        for service in ["example.com", "example.co.uk"] {
            assert_eq!(
                kept(&format!("https://{key}.hooks.{service}/")).as_deref(),
                Some(service)
            );
            assert_eq!(kept(&format!("https://{key}.{service}/")).as_deref(), Some(service));
        }
    }
    assert_eq!(kept("https://x7f3k29q8dm2lz.dev/"), None);
    assert_eq!(kept("https://x7f3k29q8dm2lz.fly.dev/"), None);
    assert_eq!(
        kept("https://a-rather-long-name.com/").as_deref(),
        Some("a-rather-long-name.com")
    );
    assert_eq!(kept("http://192.168.100.100/").as_deref(), Some("192.168.100.100"));
}

#[laravel::test]
async fn owners_see_private_work_only_in_outline(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let entry = async |tool: &str, private: bool| {
        create!(AuditEntry {
            space_id: Some(home.nano.space_id),
            user_id: Some(home.ben.id),
            nano_id: Some(home.nano.id),
            area: Area::Apps,
            did: Did::UsedTool,
            tool: Some(tool.to_owned()),
            decision: Some(Decision::Person),
            about: Some(About::Connection),
            about_id: Some(1),
            site: Some("bank.example.com".to_owned()),
            is_private: private,
            created_at: laravel::now(),
        })
        .await
    };
    entry("send_money", true).await?;

    let seen = home.log(&home.ann, "view=space").await;
    assert_eq!(seen["entries"][0]["text"], "Otto used a connected app for Ben");
    assert_eq!(seen["entries"][0]["decision"], "Its person said yes");
    assert!(
        !seen.to_string().contains("send_money") && !seen.to_string().contains("bank."),
        "{seen}"
    );

    let own = home.log(&home.ben, "").await;
    assert_eq!(own["entries"][0]["things"], json!(["send_money"]));
    assert_eq!(own["entries"][0]["site"], "bank.example.com");

    Ok(())
}

#[laravel::test]
async fn nobody_reads_about_a_space_they_are_not_in(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let outsider = person("Zoe", ApprovalMode::Ask).await?;
    audit::by(&home.ben, Did::NanoChanged).on(&home.nano).save().await?;
    audit::by(&home.ben, Did::RuleMade).save().await?;
    audit::by(&home.ben, Did::PasswordChanged).save().await?;

    // Ben only has his own, whatever he asks for...
    let own = ["Ben changed their password", "Ben made a rule", "Ben changed a nano"];
    for view in ["mine", "space", "install"] {
        let log = home.log(&home.ben, &format!("view={view}")).await;
        assert_eq!((&log["view"], &log["views"]), (&json!("mine"), &json!(["mine"])));
        assert_eq!(home.lines(&home.ben, &format!("view={view}")).await, own);
    }

    // Ann owns the space, but his rules and his login aren't hers...
    assert_eq!(home.lines(&home.ann, "view=space").await, ["Ben changed a nano"]);
    assert!(home.lines(&home.ann, "").await.is_empty());

    // Whoever runs the install hears nothing of the space...
    assert_eq!(
        home.lines(&home.installer, "view=install").await,
        ["Ben changed their password"]
    );

    for (somebody, view) in [(&outsider, "space"), (&outsider, "mine"), (&home.installer, "space")] {
        let log = home.log(somebody, &format!("view={view}")).await;
        assert_eq!(log["entries"], json!([]), "{view}");
        assert!(!log.to_string().contains("Otto"), "{log}");
        assert!(!log.to_string().contains("Ben"), "{log}");
    }

    for view in ["space", "install"] {
        home.app
            .get(format!("/settings/activity/file?view={view}"))
            .acting_as(&home.ben)
            .await
            .assert_not_found();
    }

    // Once he's gone, he keeps what's only his, and Ann keeps what he did there...
    let member = SpaceMember::query()
        .filter(SpaceMember::user_id.eq(home.ben.id))
        .filter(SpaceMember::space_id.eq(home.nano.space_id))
        .first_or_fail()
        .await?;
    assert!(members::remove(&member, &home.ben).await?);
    assert!(is_logged(Did::Left).await?);
    assert_eq!(home.lines(&home.ben, "").await, own[..2]);
    let people = home.log(&home.ann, "view=space").await["people"].to_string();
    assert!(people.contains("Ann") && people.contains("Ben"), "{people}");
    let kept = home.lines(&home.ann, "view=space").await;
    assert_eq!(kept.last().map(String::as_str), Some("Ben changed a nano"));
    assert!(kept.contains(&"Ben left the space".to_owned()), "{kept:?}");

    Ok(())
}

#[laravel::test]
async fn a_chat_is_only_linked_for_those_who_may_open_it(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let _fake = NanoAgent::fake().script([Reply::call("remember", json!({ "fact": "Oats" })), Reply::text("OK.")]);
    home.say(&home.ben, "Oats").await?;
    let chat = json!(format!("/nanos/{}", home.nano.id));

    assert_eq!(home.log(&home.ben, "").await["entries"][0]["chat"], chat);
    assert_eq!(home.log(&home.ann, "view=space").await["entries"][0]["chat"], chat);

    AuditEntry::query().delete().await?;
    let run = app::models::Run::query().first_or_fail().await?;
    create!(AuditEntry {
        space_id: Some(home.nano.space_id),
        user_id: Some(home.ben.id),
        nano_id: Some(home.nano.id),
        run_id: Some(run.id),
        area: Area::Talk,
        did: Did::UsedTool,
        tool: Some("place_call".to_owned()),
        decision: Some(Decision::Person),
        is_private: true,
        created_at: laravel::now(),
    })
    .await?;
    assert_eq!(
        home.log(&home.ann, "view=space").await["entries"][0]["chat"],
        Value::Null
    );

    Ok(())
}

#[laravel::test]
async fn deleting_a_nano_leaves_its_entries(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let _fake = NanoAgent::fake().script([Reply::call("remember", json!({ "fact": "Oats" })), Reply::text("OK.")]);
    home.say(&home.ben, "Oats").await?;

    home.app
        .delete(format!("/nanos/{}", home.nano.id))
        .acting_as(&home.ben)
        .json(json!({}))
        .await
        .assert_redirect();
    assert!(Nano::find(home.nano.id).await?.is_none());

    let log = home.log(&home.ann, "view=space").await;
    let texts: Vec<_> = log["entries"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|entry| entry["text"].clone())
        .collect();
    assert_eq!(texts, ["Ben deleted a nano", "Otto remembered something for Ben"]);
    assert_eq!(log["entries"][0]["things"], json!(["Otto"]));
    assert_eq!(log["nanos"][0]["name"], "Otto (deleted)");
    assert_eq!(log["entries"][1]["chat"], Value::Null);

    Ok(())
}

#[laravel::test]
async fn a_deleted_space_takes_its_entries_along(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    audit::by(&home.ben, Did::NanoChanged).on(&home.nano).save().await?;
    let space = app::models::Space::find_or_fail(home.nano.space_id).await?;
    // It can't be the last one that someone has...
    app::actions::spaces::create("Garden", &home.ann).await?;

    home.app
        .delete(format!("/spaces/{}", space.id))
        .acting_as(&home.ann)
        .json(json!({ "name": space.name }))
        .await
        .assert_redirect();

    // Nobody can read them from then on, and what the space had goes a moment later...
    let seen = home.lines(&home.ann, "view=space").await;
    assert!(!seen.iter().any(|line| line.contains("Ben")), "{seen:?}");
    let left = async || {
        AuditEntry::query()
            .filter(AuditEntry::space_id.eq(space.id))
            .count()
            .await
    };

    for _ in 0..500 {
        if left().await? == 0 {
            break;
        }

        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!(left().await?, 0);
    let log = home.log(&home.installer, "view=install").await;
    assert_eq!(log["entries"][0]["text"], "Ann deleted a space");
    assert!(!log["entries"].to_string().contains(&space.name), "{log}");

    Ok(())
}

#[laravel::test]
async fn an_entry_never_changes(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    audit::by(&home.ben, Did::RuleMade).save().await?;

    let changed = AuditEntry::query().update().did(Did::RuleDeleted).await;
    assert!(changed.is_err());
    assert_eq!(newest().await?.did, Did::RuleMade);

    Ok(())
}

#[laravel::test]
async fn old_entries_go_after_what_the_install_says(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;

    for days in [1, 100, 400, 1000] {
        create!(AuditEntry {
            user_id: Some(home.ben.id),
            area: Area::Settings,
            did: Did::RuleMade,
            created_at: laravel::now() - (days * 24_i64).hours(),
        })
        .await?;
    }
    let count = async || {
        AuditEntry::query()
            .filter(AuditEntry::did.eq(Did::RuleMade))
            .count()
            .await
    };

    // A year, unless someone says otherwise...
    audit::forget_old().await?;
    assert_eq!(count().await?, 2);

    let choose = async |person: &User, kept_for: &str| {
        home.app
            .put("/settings/activity")
            .acting_as(person)
            .json(json!({ "kept_for": kept_for }))
            .await
    };
    choose(&home.ann, "ninety_days").await.assert_not_found();
    assert_eq!(audit::kept_for().await?, KeptFor::OneYear);
    choose(&home.installer, "ninety_days").await.assert_redirect();
    assert_eq!(count().await?, 1);
    assert_eq!(
        home.lines(&home.installer, "view=install").await[0],
        "Ina changed how long this log is kept"
    );

    Ok(())
}

#[laravel::test]
async fn the_log_can_be_filtered_and_read_on(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    let other = Nano::factory().of(&home.ann).create().await?;

    for _ in 0..101 {
        audit::by(&home.ben, Did::NanoChanged).on(&home.nano).save().await?;
    }
    audit::by(&home.ann, Did::MemoryAdded).on(&other).save().await?;

    let first = home.log(&home.ann, "view=space").await;
    assert_eq!(first["entries"].as_array().map(Vec::len), Some(100));
    assert_eq!(first["has_more"], true);
    let last = first["entries"][99]["id"].as_u64().expect("a number");
    let rest = home.log(&home.ann, &format!("view=space&before={last}")).await;
    assert_eq!(rest["entries"].as_array().map(Vec::len), Some(2));
    assert_eq!(rest["has_more"], false);

    for filter in [
        "area=knowledge".to_owned(),
        format!("nano={}", other.id),
        format!("person={}", home.ann.id),
    ] {
        let lines = home.lines(&home.ann, &format!("view=space&{filter}")).await;
        assert_eq!(lines, ["Ann added a memory"], "{filter}");
    }

    for filter in ["decision=person", "to=2020-01-01", "from=2999-01-01"] {
        assert!(
            home.lines(&home.ann, &format!("view=space&{filter}")).await.is_empty(),
            "{filter}"
        );
    }

    Ok(())
}

#[laravel::test]
async fn a_name_is_never_a_formula_in_the_file(app: Application) -> laravel::Result<()> {
    let mut home = Home::new(app).await?;
    let nano = &mut home.nano;
    update!(nano {
        name: "=HYPERLINK(\"https://evil.test\")"
    })
    .await?;
    audit::by(&home.ben, Did::NanoChanged).on(&home.nano).save().await?;

    let file = home
        .app
        .get("/settings/activity/file")
        .acting_as(&home.ben)
        .await
        .assert_ok()
        .text();
    assert!(file.contains("Ben changed a nano"), "{file}");
    assert!(file.contains("\"'=HYPERLINK("), "{file}");
    assert_eq!(newest().await?.did, Did::LogDownloaded);

    // The install's log says who took it away too...
    home.app
        .get("/settings/activity/file?view=install")
        .acting_as(&home.installer)
        .await
        .assert_ok();
    assert_eq!(newest().await?.did, Did::InstallLogDownloaded);
    assert_eq!(
        home.lines(&home.installer, "view=install").await,
        ["Ina downloaded the log of this install"]
    );

    Ok(())
}

#[laravel::test]
async fn logins_that_fail_are_in_it_once_an_hour(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;

    for _ in 0..3 {
        home.app
            .post("/login")
            .json(json!({ "email": home.ben.email, "password": "not it" }))
            .await;
    }
    let failed = AuditEntry::query()
        .filter(AuditEntry::did.eq(Did::LoginFailed))
        .count()
        .await?;
    assert_eq!(failed, 1);

    home.app
        .command(&format!("reset-password {}", home.ben.email))
        .await
        .assert_successful();
    assert!(is_logged(Did::PasswordReset).await?);

    Ok(())
}

#[test]
fn every_tool_has_words_of_its_own() {
    let tools = serde_json::to_value(tools()).expect("the tools");
    let names: Vec<_> = tools
        .as_array()
        .expect("a list")
        .iter()
        .map(|tool| tool["name"].as_str().expect("a name"))
        .collect();

    for name in &names {
        let (_, words) = calls::words(name).unwrap_or_else(|| panic!("say what {name} does, in calls::words"));
        let (did, _) = words.split_once(' ').expect("more than a word");
        assert!(
            did == "read" || !calls::wanted(words).starts_with(&format!("{did} ")),
            "say what “{did}” is after “wanted to”, in calls::wanted"
        );
    }

    for name in ONLY_LOOK {
        assert!(names.contains(&name) || calls::words(name).is_some(), "{name}");
    }

    assert_eq!(calls::wanted("used a connected app"), "use a connected app");
}

#[laravel::test]
async fn only_owners_and_the_installer_have_more_than_their_own(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;

    assert_eq!(home.log(&home.ann, "").await["views"], json!(["mine", "space"]));
    assert_eq!(home.log(&home.ben, "").await["views"], json!(["mine"]));
    assert_eq!(
        home.log(&home.installer, "").await["views"],
        json!(["mine", "space", "install"])
    );

    SpaceMember::query()
        .filter(SpaceMember::user_id.eq(home.ben.id))
        .filter(SpaceMember::space_id.eq(home.nano.space_id))
        .update()
        .role(Role::Owner)
        .await?;
    assert_eq!(home.log(&home.ben, "").await["views"], json!(["mine", "space"]));

    Ok(())
}

#[laravel::test]
async fn a_nano_that_is_gone_says_so_by_name_only(app: Application) -> laravel::Result<()> {
    let home = Home::new(app).await?;
    nanos::retire(home.nano.clone(), &Sandbox::fake(), false, Some((&home.ben).into())).await?;

    let entry = newest().await?;
    assert_eq!(
        (entry.did, entry.last_name.as_deref()),
        (Did::NanoDeleted, Some("Otto"))
    );

    Ok(())
}
