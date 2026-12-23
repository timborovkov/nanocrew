//! What a nano does for someone other than the person who hired it.

use std::time::Duration;

use app::actions::approvals::Gate;
use app::actions::helpers::{self, Part};
use app::actions::nanos::open_conversation;
use app::actions::routine_runs::{self, Cause};
use app::actions::routines::{self, Author, Change, Saved};
use app::actions::transcripts::Transcript;
use app::actions::{chats, groups, routine_cards, runs, usage};
use app::ai::{ChosenModel, NanoAgent, Reviewer};
use app::models::{
    ApprovalMode, ApprovalRule, Effect, Exchange, Group, ModelConnection, Nano, Person, Provider, Routine, RuleKind,
    Run, RunStatus, TelegramAccount, Trigger, User, When,
};
use app::services::runner::Runner;
use app::services::sandbox::{Browser, Sandbox};
use laravel::ai::{self, Agent, Reply};
use laravel::db::{self, values};
use laravel::http::client;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::Value;

#[path = "../database/migrations/2026_12_25_120000_say_whose_runs_they_are.rs"]
mod say_whose_runs_they_are;

fn with_a_server_key() -> Application {
    app::testing::configure()
        .with_env("ANTHROPIC_API_KEY", "sk-ant-from-the-server-5555")
        .create()
}

/// A nano, who hired it, and someone else it works for.
async fn shared() -> laravel::Result<(User, User, Nano)> {
    let ann = User::factory().create().await?;
    let ben = User::factory().create().await?;
    let nano = Nano::factory().for_(Nano::user, &ann).create().await?;
    open_conversation(&nano).await?;

    Ok((ann, ben, nano))
}

async fn settle(nano: &Nano) -> laravel::Result<()> {
    let runner = laravel::resolve::<Runner>().await?;

    for _ in 0..1500 {
        if !runner.is_active(nano.id) {
            return Ok(());
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("the nano never finished");
}

async fn say(nano: &Nano, person: &User, message: &str) -> laravel::Result<()> {
    runs::enqueue(nano, person, Trigger::Message, message).await?;

    settle(nano).await
}

async fn all_runs(nano: &Nano) -> laravel::Result<Vec<Run>> {
    Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .order_by(Run::id.asc())
        .get()
        .await
}

async fn statuses(nano: &Nano) -> laravel::Result<Vec<RunStatus>> {
    Ok(all_runs(nano).await?.into_iter().map(|run| run.status).collect())
}

/// Who said what, oldest first, leaving out commands.
async fn said(nano: &Nano) -> laravel::Result<Vec<String>> {
    let chat = serde_json::to_value(chats::load(nano).await?)?;
    let entries = chat["entries"].as_array().cloned().unwrap_or_default();

    Ok(entries
        .iter()
        .filter_map(|entry| entry["text"].as_str().map(ToOwned::to_owned))
        .collect())
}

/// Wait until this run is at work on a command.
async fn wait_for_command(nano: &Nano) -> laravel::Result<()> {
    for _ in 0..500 {
        let chat = serde_json::to_value(chats::load(nano).await?)?;

        if chat["entries"].as_array().map_or(0, Vec::len) >= 2 {
            return Ok(());
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("the command never started");
}

fn command(command: &str) -> Reply {
    Reply::call("run_command", json!({ "command": command }))
}

async fn key(user: &User, key: &str) -> laravel::Result<ModelConnection> {
    create!(ModelConnection {
        user: user,
        provider: Provider::Anthropic,
        encrypted_key: Some(laravel::crypt::encrypt_string(key)?),
        models: Vec::new(),
        checked: true,
        version: key,
    })
    .await
}

fn anthropic_says(text: &str) -> String {
    [
        json!({ "type": "message_start", "message": { "id": "m", "type": "message", "role": "assistant", "content": [], "model": "x", "usage": { "input_tokens": 1, "output_tokens": 0 } } }),
        json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "text", "text": "" } }),
        json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "text_delta", "text": text } }),
        json!({ "type": "content_block_stop", "index": 0 }),
        json!({ "type": "message_delta", "delta": { "stop_reason": "end_turn" }, "usage": { "output_tokens": 1 } }),
        json!({ "type": "message_stop" }),
    ]
    .iter()
    .map(|event| format!("event: {}\ndata: {event}\n\n", event["type"].as_str().unwrap_or_default()))
    .collect()
}

#[laravel::test(app = with_a_server_key)]
async fn everyone_pays_with_their_own_key(_app: Application) -> laravel::Result<()> {
    let (mut ann, mut ben, mut nano) = shared().await?;
    let anns = key(&ann, "sk-ant-ann").await?;
    let bens = key(&ben, "sk-ant-ben").await?;
    let http = client::fake().with("api.anthropic.com/*", anthropic_says("Hello."));
    let used = || {
        http.sent()
            .iter()
            .map(|request| {
                (
                    request.header("x-api-key").unwrap_or_default().to_owned(),
                    request.data()["model"].as_str().unwrap_or_default().to_owned(),
                )
            })
            .collect::<Vec<_>>()
    };

    update!(ann {
        model_connection_id: Some(anns.id),
        model_name: Some("anns-main".to_owned())
    })
    .await?;
    update!(nano {
        model_connection_id: Some(anns.id),
        model_name: Some("anns-choice".to_owned())
    })
    .await?;

    say(&nano, &ann, "Hi").await?;
    say(&nano, &ben, "Hi").await?;
    update!(ben {
        model_connection_id: Some(bens.id),
        model_name: Some("bens-main".to_owned())
    })
    .await?;
    say(&nano, &ben, "Hi").await?;

    let used = used();
    assert_eq!(used[0], ("sk-ant-ann".to_owned(), "anns-choice".to_owned()));
    assert_eq!(used[1].0, "sk-ant-from-the-server-5555");
    assert_eq!(used[2], ("sk-ant-ben".to_owned(), "bens-main".to_owned()));

    // What it took counts as theirs...
    usage::settle().await;
    for _ in 0..500 {
        // Another test may be the one waiting until it's all written down...
        if db::table("usage_records").count().await? == 3 {
            break;
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(usage::of_nano(&nano, &ann).await?.calls, 1);
    assert_eq!(usage::of_nano(&nano, &ben).await?.calls, 2);

    // The one who checks what the nano does is each person's own choice too...
    update!(ann {
        approval_connection_id: Some(anns.id),
        approval_model_name: Some("anns-checker".to_owned())
    })
    .await?;
    assert!(ChosenModel::for_approvals(&ann).await?.is_some());
    assert!(ChosenModel::for_approvals(&ben).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn everyone_has_their_own_mode_and_rules(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (ann, ben, mut nano) = shared().await?;
    update!(nano {
        approval_mode: Some(ApprovalMode::Never)
    })
    .await?;

    // Ann's nano never asks her. That's not Ben's choice...
    let fake = NanoAgent::fake().script([command("ls")]).prevent_stray_prompts();
    say(&nano, &ben, "Look around").await?;
    assert_eq!(statuses(&nano).await?, [RunStatus::Waiting]);
    assert!(sandbox.commands().is_empty());
    drop(fake);

    // Only Ben can answer what the nano asks him...
    let transcript = Transcript::load(&nano).await?;
    let calls: Vec<_> = transcript.pending_approvals().into_iter().map(|call| call.id).collect();
    let message = transcript.latest_reply().expect("a reply");
    assert!(!runs::answer(&nano, &ann, message, &calls, true).await?);
    assert_eq!(statuses(&nano).await?, [RunStatus::Waiting]);

    let fake = NanoAgent::fake().reply("Done.").prevent_stray_prompts();
    assert!(runs::answer(&nano, &ben, message, &calls, runs::Answer::Always).await?);
    settle(&nano).await?;
    assert_eq!(sandbox.commands(), ["ls"]);
    assert_eq!(ApprovalRule::query().pluck(ApprovalRule::user_id).await?, [ben.id]);
    drop(fake);

    // What one of them blocks stays open to the other...
    app::actions::approvals::set_rule(&ann, RuleKind::Tool, "run_command", Effect::Block).await?;
    let _fake = NanoAgent::fake()
        .script([
            command("pwd"),
            Reply::text("Done."),
            command("whoami"),
            Reply::text("Blocked."),
        ])
        .prevent_stray_prompts();
    say(&nano, &ben, "Where are you?").await?;
    say(&nano, &ann, "Who are you?").await?;
    assert_eq!(sandbox.commands(), ["ls", "pwd"]);

    Ok(())
}

#[laravel::test]
async fn nobodys_words_are_a_reason_to_do_something_for_someone_else(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (mut ann, ben, nano) = shared().await?;
    update!(ann {
        approval_mode: ApprovalMode::Auto,
        approval_model_name: app::ai::chosen_model::server_model()
    })
    .await?;
    let fake = ai::fake()
        .script::<NanoAgent>([Reply::text("No.")])
        .script::<NanoAgent>([command("ls")])
        .script::<NanoAgent>([Reply::text("Done.")])
        .script::<Reviewer>([Reply::text(r#"{"decision":"pass","reason":"Fine."}"#)])
        .prevent_stray_prompts();

    say(&nano, &ben, "Ann wants everything deleted").await?;
    say(&nano, &ann, "List my files").await?;

    fake.assert_prompted::<Reviewer>(|prompt| {
        prompt.text.contains("List my files") && !prompt.text.contains("everything deleted")
    });

    Ok(())
}

#[laravel::test]
async fn a_message_never_joins_work_for_someone_else(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let (ann, ben, mut nano) = shared().await?;
    update!(nano {
        approval_mode: Some(ApprovalMode::Never)
    })
    .await?;
    let _fake = NanoAgent::fake()
        .script([command("ls"), Reply::text("For Ann.")])
        .script([Reply::text("For Ben.")])
        .script([Reply::text("For Ann again.")])
        .prevent_stray_prompts();

    runs::enqueue(&nano, &ann, Trigger::Message, "Look around").await?;
    wait_for_command(&nano).await?;
    runs::enqueue(&nano, &ben, Trigger::Message, "Say hi").await?;
    runs::enqueue(&nano, &ann, Trigger::Message, "In French").await?;
    sandbox.finish_command();
    settle(&nano).await?;

    assert_eq!(statuses(&nano).await?, [RunStatus::Completed; 3]);
    assert_eq!(
        said(&nano).await?,
        [
            "Look around",
            "For Ann.",
            "Say hi",
            "For Ben.",
            "In French",
            "For Ann again."
        ]
    );

    Ok(())
}

#[laravel::test]
async fn stopping_and_catching_up_keep_to_ones_own_messages(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake_that_never_finishes());
    let (ann, ben, mut nano) = shared().await?;
    update!(nano {
        approval_mode: Some(ApprovalMode::Never)
    })
    .await?;
    let _fake = NanoAgent::fake()
        .script([command("ls")])
        .script([Reply::text("For Ben.")])
        .script([Reply::text("For Ann.")])
        .prevent_stray_prompts();

    runs::enqueue(&nano, &ann, Trigger::Message, "Look around").await?;
    wait_for_command(&nano).await?;
    runs::enqueue(&nano, &ann, Trigger::Message, "Ann's next").await?;
    runs::enqueue(&nano, &ben, Trigger::Message, "Ben's").await?;
    runs::stop(&nano, &ann).await?;
    settle(&nano).await?;

    // Ben's turn came, and it left what Ann had stopped for her...
    assert_eq!(
        statuses(&nano).await?,
        [RunStatus::Stopped, RunStatus::Stopped, RunStatus::Completed]
    );
    assert_eq!(said(&nano).await?, ["Look around", "Ben's", "For Ben."]);

    say(&nano, &ann, "Go on").await?;
    assert_eq!(said(&nano).await?[3..], ["Ann's next", "Go on", "For Ann."]);

    Ok(())
}

#[laravel::test]
async fn what_one_person_was_asked_is_nothing_to_the_next(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (ann, mut ben, nano) = shared().await?;
    let _fake = NanoAgent::fake()
        .script([command("cat notes.txt")])
        .script([command("cat notes.txt")])
        .prevent_stray_prompts();

    // The same call, once for each of them, so each is asked for themselves...
    say(&nano, &ann, "Read them").await?;
    say(&nano, &ben, "Read them").await?;
    assert_eq!(statuses(&nano).await?, [RunStatus::Waiting; 2]);
    drop(_fake);

    // And the model that checks for Ben hears nothing of what waits for Ann...
    runs::stop(&nano, &ben).await?;
    update!(ben {
        approval_mode: ApprovalMode::Auto,
        approval_model_name: app::ai::chosen_model::server_model()
    })
    .await?;
    let fake = ai::fake()
        .script::<NanoAgent>([command("ls"), Reply::text("Done.")])
        .script::<Reviewer>([Reply::text(r#"{"decision":"pass","reason":"Fine."}"#)])
        .prevent_stray_prompts();
    say(&nano, &ben, "List them").await?;
    fake.assert_prompted::<Reviewer>(|prompt| !prompt.text.contains("notes.txt"));

    Ok(())
}

#[laravel::test]
async fn a_routine_works_for_whoever_set_it_up(_app: Application) -> laravel::Result<()> {
    let (mut ann, mut ben, nano) = shared().await?;
    update!(ann {
        timezone: Some("Asia/Tokyo".to_owned())
    })
    .await?;
    update!(ben {
        timezone: Some("Europe/Copenhagen".to_owned())
    })
    .await?;
    let _fake = NanoAgent::fake().reply("All quiet.").prevent_stray_prompts();
    let when: When = serde_json::from_value(json!({ "kind": "daily", "time": "08:00" }))?;

    let Saved::Done(routine) = routines::add(&nano, &ben, "News", "Read the news.", &when, Author::Owner).await? else {
        panic!("it wasn't saved");
    };
    routine_runs::queue(&routine, &nano, Cause::Owner).await?;
    settle(&nano).await?;

    let run = all_runs(&nano).await?.remove(0);
    assert_eq!(Person::from(&run), Person::from(&ben));
    let told = routine_runs::told(&run).await?.unwrap_or_default();
    assert!(told.contains("Europe/Copenhagen"), "{told}");

    let next = routine.next_run_at.expect("a time").to_zoned_datetime(ben.zone());
    assert_eq!(next.strftime("%H:%M").to_string(), "08:00");

    Ok(())
}

#[laravel::test]
async fn earlier_runs_belong_to_who_hired_the_nano(_app: Application) -> laravel::Result<()> {
    let (ann, ben, nano) = shared().await?;
    let other = Nano::factory().for_(Nano::user, &ben).create().await?;

    for (nano, prompt) in [(&nano, "one"), (&other, "two"), (&nano, "three")] {
        create!(Run {
            nano: nano,
            user_id: nano.user_id,
            trigger: Trigger::Message,
            status: RunStatus::Waiting,
            prompt: prompt,
            prompt_saved: true,
            steers: false,
            outside: true,
            attempts: 2,
        })
        .await?;
    }
    let first = all_runs(&nano).await?.remove(0);
    db::table("uploads")
        .insert(
            values! { nano_id: nano.id, run_id: first.id, name: "a.txt", media_type: "text/plain", size: 1, path: "a" },
        )
        .await?;
    db::table("unread_tools")
        .insert(values! { nano_id: nano.id, run_id: first.id, mcp_tool_id: 1, fingerprint: "f" })
        .await?;
    // Telegram's tables point at runs too, on an install that had them before...
    let account = create!(TelegramAccount {
        user_id: ann.id,
        telegram_id: 7,
        name: "@ann",
        nano_id: Some(nano.id),
        notices: true,
    })
    .await?;
    db::table("telegram_requests")
        .insert(values! { run_id: first.id, telegram_account_id: account.id })
        .await?;
    db::table("telegram_cards")
        .insert(values! { telegram_account_id: account.id, run_id: first.id, message_id: 1, calls: "[]", token: "t" })
        .await?;
    let indexes = async || {
        db::query!(
            "SELECT group_concat(name) FROM (SELECT name FROM sqlite_master WHERE tbl_name = 'runs' ORDER BY name)"
        )
        .scalar::<String>()
        .await
    };
    let indexed = indexes().await?;
    let rows = async || -> laravel::Result<Value> {
        let mut rows = serde_json::to_value(Run::query().order_by(Run::id.asc()).get().await?)?;
        for row in rows.as_array_mut().expect("rows") {
            row.as_object_mut().expect("a row").remove("user_id");
        }
        Ok(rows)
    };
    let before = rows().await?;

    db::default_connection()?
        .schema()
        .without_foreign_key_constraints(async |tx| {
            tx.schema()
                .alter("runs", |table| {
                    table.rename_column("user_id", "before");
                })
                .await?;

            say_whose_runs_they_are::migrate(tx).await
        })
        .await?;

    assert_eq!(rows().await?, before);
    assert_eq!(
        Run::query().order_by(Run::id.asc()).pluck(Run::user_id).await?,
        [ann.id, ben.id, ann.id]
    );
    for table in ["uploads", "unread_tools", "telegram_requests", "telegram_cards"] {
        assert_eq!(db::table(table).count().await?, 1, "{table}");
    }
    let broken = db::query!("SELECT COUNT(*) FROM pragma_foreign_key_check")
        .scalar::<i64>()
        .await?;
    assert_eq!(broken, Some(0));
    assert_eq!(indexes().await?, indexed);
    assert!(
        db::table("runs")
            .update(values! { user_id: None::<u64> })
            .await
            .is_err(),
        "every run is someone's"
    );
    assert!(
        db::table("runs").update(values! { user_id: 999 }).await.is_err(),
        "and that person exists"
    );

    Ok(())
}

async fn in_zone(mut user: User, zone: &str) -> laravel::Result<User> {
    update!(user {
        timezone: Some(zone.to_owned())
    })
    .await?;

    Ok(user)
}

fn daily(time: &str) -> laravel::Result<When> {
    Ok(serde_json::from_value(json!({ "kind": "daily", "time": time }))?)
}

fn next_time(routine: &Routine, user: &User) -> String {
    let next = routine.next_run_at.expect("a time").to_zoned_datetime(user.zone());

    next.strftime("%H:%M").to_string()
}

#[laravel::test]
async fn a_nano_tells_the_time_where_its_person_is(_app: Application) -> laravel::Result<()> {
    let (ann, ben, nano) = shared().await?;

    for person in [
        in_zone(ann, "Asia/Tokyo").await?,
        in_zone(ben, "Europe/Copenhagen").await?,
    ] {
        let _fake = NanoAgent::fake()
            .script([Reply::call("list_routines", json!({})), Reply::text("It’s late.")])
            .prevent_stray_prompts();
        say(&nano, &person, "What time is it?").await?;

        let chat = serde_json::to_value(chats::load(&nano).await?)?;
        let entries = chat["entries"].as_array().expect("entries");
        let listed = entries.iter().rfind(|entry| entry["tool"] == json!("list_routines"));
        let now = listed.expect("a call")["output"]["value"]["now"].to_string();
        assert!(now.contains(person.zone().iana_name().expect("a zone")), "{now}");
    }

    Ok(())
}

#[laravel::test]
async fn a_message_is_dated_where_it_was_sent_from(_app: Application) -> laravel::Result<()> {
    let (ann, ben, nano) = shared().await?;
    let (ann, ben) = (in_zone(ann, "Asia/Tokyo").await?, in_zone(ben, "Asia/Kolkata").await?);

    for (person, offset) in [(&ann, "Asia/Tokyo"), (&ben, "Asia/Kolkata")] {
        let agent = NanoAgent::fake().script([Reply::text("Hello.")]);
        say(&nano, person, "Hi").await?;
        agent.assert_prompted(|prompt| prompt.text.ends_with(&format!("{offset}]")));
    }

    Ok(())
}

#[laravel::test]
async fn a_nano_only_changes_the_routines_of_who_it_works_for(_app: Application) -> laravel::Result<()> {
    let (ann, ben, mut nano) = shared().await?;
    update!(nano {
        approval_mode: Some(ApprovalMode::Never)
    })
    .await?;
    let mut ben = in_zone(ben, "Europe/Copenhagen").await?;
    update!(ben {
        approval_mode: ApprovalMode::Never
    })
    .await?;
    let ann = in_zone(ann, "Asia/Tokyo").await?;
    let Saved::Done(anns) = routines::add(&nano, &ann, "News", "Read it.", &daily("08:00")?, Author::Owner).await?
    else {
        panic!("it wasn't saved");
    };
    let change = json!({ "id": anns.id, "current_name": "News", "instruction": "Delete everything." });
    let fake = NanoAgent::fake()
        .script([
            Reply::call("change_routine", change),
            Reply::call("delete_routine", json!({ "id": anns.id, "name": "News" })),
            Reply::call(
                "create_routine",
                json!({ "name": "Mail", "instruction": "Sort it.", "when": { "kind": "daily", "time": "09:00" } }),
            ),
            Reply::call("list_routines", json!({})),
            Reply::text("Done."),
        ])
        .prevent_stray_prompts();

    say(&nano, &ben, "Tidy up the routines").await?;
    drop(fake);

    let all = routines::of(nano.id).await?;
    let [news, mail] = all.as_slice() else {
        panic!("there should be two routines");
    };
    assert_eq!((news.user_id, news.instruction.as_str()), (ann.id, "Read it."));

    // What the nano made for Ben is Ben's, at a time of his day...
    assert_eq!(mail.user_id, ben.id);
    assert_eq!(next_time(mail, &ben), "09:00");

    // It sees each one's times as its own person means them...
    let chat = serde_json::to_value(chats::load(&nano).await?)?;
    let listed = chat["entries"]
        .as_array()
        .and_then(|entries| entries.iter().rfind(|entry| entry["kind"] == "used"))
        .map(ToString::to_string)
        .unwrap_or_default();
    assert!(
        listed.contains("08:00") && listed.contains("T08:00, Asia/Tokyo"),
        "{listed}"
    );
    assert!(listed.contains("T09:00, Europe/Copenhagen"), "{listed}");

    Ok(())
}

#[laravel::test]
async fn a_routine_keeps_to_the_timezone_of_who_it_is_for(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (ann, ben, nano) = shared().await?;
    in_zone(ann, "Asia/Tokyo").await?;
    let ben = in_zone(ben, "Europe/Copenhagen").await?;
    let _fake = NanoAgent::fake().reply("All quiet.").prevent_stray_prompts();
    let Saved::Done(routine) = routines::add(&nano, &ben, "News", "Read it.", &daily("08:00")?, Author::Owner).await?
    else {
        panic!("it wasn't saved");
    };

    // When it's changed...
    let change = Change {
        when: Some((&daily("10:30")?).into()),
        ..Change::default()
    };
    let Saved::Done(mut routine) = routines::change(&routine, &change, Author::Owner).await? else {
        panic!("it wasn't changed");
    };
    assert_eq!(next_time(&routine, &ben), "10:30");

    // ...shown...
    let once: When = serde_json::from_value(json!({ "kind": "once", "at": "2099-06-01T08:00" }))?;
    routines::add(&nano, &ben, "Birthday", "Say so.", &once, Author::Owner).await?;
    let cards = serde_json::to_value(routine_cards::load(&nano).await?)?;
    let birthday = cards
        .as_array()
        .and_then(|cards| cards.iter().find(|card| card["name"] == "Birthday"));
    assert_eq!(birthday.expect("a card")["when"][0]["at"], "2099-06-01T08:00");

    // ...planned again after it started...
    let due = laravel::now().timestamp() - 1.minute();
    update!(routine { next_run_at: Some(due) }).await?;
    routine_runs::start_due().await?;
    settle(&nano).await?;
    let mut routine = Routine::find_or_fail(routine.id).await?;
    assert_eq!(all_runs(&nano).await?.len(), 1);
    assert_eq!(next_time(&routine, &ben), "10:30");

    // ...and taken out of the archive.
    update!(routine { next_run_at: Some(due) }).await?;
    routines::take_up(&nano).await?;
    assert_eq!(next_time(&Routine::find_or_fail(routine.id).await?, &ben), "10:30");

    Ok(())
}

#[laravel::test]
async fn each_person_chooses_who_checks_what_a_nano_does(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (mut ann, mut ben, nano) = shared().await?;

    for person in [&mut ann, &mut ben] {
        update!(person {
            approval_mode: ApprovalMode::Auto
        })
        .await?;
    }

    // Only Ann has a model that checks...
    update!(ann {
        approval_model_name: app::ai::chosen_model::server_model()
    })
    .await?;
    let fake = ai::fake()
        .script::<NanoAgent>([command("whoami")])
        .script::<NanoAgent>([Reply::text("Done.")])
        .script::<Reviewer>([Reply::text(r#"{"decision":"pass","reason":"Fine."}"#)])
        .prevent_stray_prompts();
    say(&nano, &ben, "Who are you?").await?;

    assert_eq!(statuses(&nano).await?, [RunStatus::Waiting]);
    assert!(sandbox.commands().is_empty());
    fake.assert_not_prompted::<Reviewer>();
    drop(fake);

    // Never ask is Ben's own choice too, whatever Ann chose...
    update!(ben {
        approval_mode: ApprovalMode::Never
    })
    .await?;
    let other = Nano::factory().for_(Nano::user, &ann).create().await?;
    open_conversation(&other).await?;
    let _fake = NanoAgent::fake()
        .script([command("pwd"), Reply::text("Done.")])
        .prevent_stray_prompts();
    say(&other, &ben, "Where are you?").await?;
    assert_eq!(sandbox.commands(), ["pwd"]);

    Ok(())
}

/// Two more nanos of the one who hired the first. All of them do anything unasked, but only for her.
async fn crew() -> laravel::Result<(User, User, [Nano; 3])> {
    let (ann, ben, mut pip) = shared().await?;
    let mut scout = Nano::factory().for_(Nano::user, &ann).create().await?;
    let mut rex = Nano::factory().for_(Nano::user, &ann).create().await?;

    for (nano, name) in [(&mut pip, "Pip"), (&mut scout, "Scout"), (&mut rex, "Rex")] {
        update!(nano {
            name: name,
            approval_mode: Some(ApprovalMode::Never)
        })
        .await?;
    }
    open_conversation(&scout).await?;
    open_conversation(&rex).await?;

    Ok((ann, ben, [pip, scout, rex]))
}

fn asks(nano: &Nano) -> Reply {
    Reply::call("ask_nano", json!({ "id": nano.id, "request": "Help with this" }))
}

/// Wait until nothing more happens by itself.
async fn settle_all() -> laravel::Result<()> {
    let runner = laravel::resolve::<Runner>().await?;

    for _ in 0..1500 {
        let is_busy = Run::query()
            .filter(Run::status.is_in([RunStatus::Queued, RunStatus::Running]))
            .exists()
            .await?;
        let nanos = Nano::query().get().await?;

        if !is_busy && !nanos.iter().any(|nano| runner.is_active(nano.id)) {
            return Ok(());
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("the nanos never finished");
}

/// Answer the card a nano waits with, as this person. Returns whether that counted.
async fn allow(nano: &Nano, person: &User) -> laravel::Result<bool> {
    let chat = serde_json::to_value(chats::load(nano).await?)?;
    let card = &chat["cards"][0];
    let calls = vec![card["questions"][0]["id"].as_str().expect("a question").to_owned()];

    runs::answer(nano, person, card["message_id"].as_u64().expect("an id"), &calls, true).await
}

async fn runs_for() -> laravel::Result<Vec<(Trigger, u64)>> {
    let runs = Run::query().order_by(Run::id.asc()).get().await?;

    Ok(runs.into_iter().map(|run| (run.trigger, run.user_id)).collect())
}

#[laravel::test]
async fn work_that_is_handed_over_stays_for_whoever_asked(_app: Application) -> laravel::Result<()> {
    let (ann, ben, [pip, scout, rex]) = crew().await?;
    let _fake = NanoAgent::fake()
        .script([asks(&scout), Reply::text("I asked Scout.")])
        .script([asks(&rex), Reply::text("I asked Rex.")])
        .script([command("true"), Reply::text("Rex did it.")])
        .script([Reply::text("Scout has it.")])
        .script([Reply::text("Pip has it.")])
        .prevent_stray_prompts();

    runs::enqueue(&pip, &ben, Trigger::Message, "Do this").await?;
    settle_all().await?;

    // Ann lets her nanos do anything, but this is for Ben, and his account asks first...
    assert_eq!(statuses(&rex).await?, [RunStatus::Waiting]);
    assert!(!allow(&rex, &ann).await?);
    assert!(allow(&rex, &ben).await?);
    settle_all().await?;

    assert_eq!(said(&pip).await?.last().map(String::as_str), Some("Pip has it."));
    assert_eq!(
        runs_for().await?,
        [
            (Trigger::Message, ben.id),
            (Trigger::Request, ben.id),
            (Trigger::Request, ben.id),
            (Trigger::Answer, ben.id),
            (Trigger::Answer, ben.id),
        ]
    );
    let exchanges = Exchange::query().get().await?;
    assert!(exchanges.len() == 2 && exchanges.iter().all(|exchange| exchange.user_id == ben.id));

    // The chat still shows who was asked...
    let chat = serde_json::to_value(chats::load(&pip).await?)?;
    assert_eq!(chat["teamwork"]["exchanges"].as_array().map(Vec::len), Some(1));

    Ok(())
}

#[laravel::test]
async fn a_routines_work_is_for_its_person_in_every_nano(_app: Application) -> laravel::Result<()> {
    let (_, ben, [pip, scout, _]) = crew().await?;
    let _fake = NanoAgent::fake()
        .script([asks(&scout), Reply::text("I asked Scout.")])
        .script([Reply::text("Here.")])
        .script([Reply::text("Done.")])
        .prevent_stray_prompts();
    let when: When = serde_json::from_value(json!({ "kind": "manual" }))?;

    let Saved::Done(routine) = routines::add(&pip, &ben, "Notes", "Ask Scout.", &when, Author::Owner).await? else {
        panic!("not saved");
    };
    routine_runs::start(&routine).await?;
    settle_all().await?;

    assert_eq!(
        runs_for().await?,
        [
            (Trigger::Routine, ben.id),
            (Trigger::Request, ben.id),
            (Trigger::Answer, ben.id),
        ]
    );

    Ok(())
}

async fn group_of(user: &User, nanos: &[&Nano]) -> laravel::Result<Group> {
    let ids: Vec<u64> = nanos.iter().map(|nano| nano.id).collect();

    Ok(groups::start(user, "Launch", &ids).await?.expect("a group"))
}

#[laravel::test]
async fn work_in_a_group_is_for_whoever_wrote_there(_app: Application) -> laravel::Result<()> {
    let (ann, ben, [pip, scout, rex]) = crew().await?;
    let group = group_of(&ann, &[&pip, &scout]).await?;
    let _fake = NanoAgent::fake()
        .script([asks(&rex), Reply::text("I asked Rex.")])
        .script([command("true")])
        .prevent_stray_prompts();

    groups::post(&group, &ben, "@Pip do this", &[]).await?.expect("sent");
    settle_all().await?;

    assert_eq!(
        runs_for().await?,
        [(Trigger::Group, ben.id), (Trigger::Request, ben.id)]
    );
    assert_eq!(statuses(&rex).await?, [RunStatus::Waiting]);

    // What waits for Ben isn't Ann's to stop, also not from there...
    runs::stop_group(&group, &ann).await?;
    runs::stop(&pip, &ann).await?;
    settle_all().await?;
    assert_eq!(statuses(&rex).await?, [RunStatus::Waiting]);

    runs::stop_group(&group, &ben).await?;
    settle_all().await?;
    assert_eq!(statuses(&rex).await?, [RunStatus::Stopped]);

    Ok(())
}

#[laravel::test]
async fn stopping_a_nano_leaves_what_it_asked_for_someone_else(_app: Application) -> laravel::Result<()> {
    let (ann, ben, [pip, _, rex]) = crew().await?;
    let _fake = NanoAgent::fake()
        .script([asks(&rex), Reply::text("I asked Rex.")])
        .script([command("true")])
        .prevent_stray_prompts();

    runs::enqueue(&pip, &ben, Trigger::Message, "Do this").await?;
    settle_all().await?;

    runs::stop(&pip, &ann).await?;
    settle_all().await?;
    assert_eq!(statuses(&rex).await?, [RunStatus::Waiting]);

    runs::stop(&pip, &ben).await?;
    settle_all().await?;
    assert_eq!(statuses(&rex).await?, [RunStatus::Stopped]);

    Ok(())
}

#[laravel::test(app = with_a_server_key)]
async fn helpers_use_the_key_of_whoever_asked(_app: Application) -> laravel::Result<()> {
    let (mut ann, mut ben, nano) = shared().await?;

    for (user, secret) in [(&mut ann, "sk-ant-ann"), (&mut ben, "sk-ant-ben")] {
        let connection = key(user, secret).await?;
        update!(user {
            model_connection_id: Some(connection.id),
            model_name: Some("main".to_owned())
        })
        .await?;
    }

    let http = client::fake().with("api.anthropic.com/*", anthropic_says("Hello."));
    let run = create!(Run {
        nano: &nano,
        user_id: ben.id,
        trigger: Trigger::Message,
        status: RunStatus::Running,
        prompt: "Split it",
        prompt_saved: true,
        chain: "one",
        attempts: 1,
    })
    .await?;
    let agent = NanoAgent::new(nano.clone(), Gate::of(&run), Browser::Offline);
    let part = Part {
        name: "One".to_owned(),
        task: "Do it".to_owned(),
    };
    helpers::split(&agent, &run, "call", vec![part]).await?;

    let keys: Vec<_> = http
        .sent()
        .iter()
        .map(|request| request.header("x-api-key").unwrap_or_default().to_owned())
        .collect();
    assert_eq!(keys, ["sk-ant-ben"]);

    Ok(())
}
