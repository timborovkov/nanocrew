use std::sync::{Arc, Mutex};
use std::time::Duration;

use app::actions::chats;
use app::actions::memories;
use app::actions::nanos::{Profile, hire, open_conversation, remove_leftover_computers};
use app::actions::runs;
use app::actions::transcripts::Transcript;
use app::ai::NanoAgent;
use app::models::{Computer, Nano, Room, Run, RunStatus, Trigger, User};
use app::services::feed::{Audience, Feed, FeedEvent};
use app::services::runner::Runner;
use app::services::sandbox::Sandbox;
use app::testing::{owner, settle, space_of};
use laravel::ai::{Agent, Reply};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;

async fn send(app: &Application, user: &User, nano: &Nano, message: &str) -> laravel::Result<()> {
    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(user)
        .json(json!({ "message": message }))
        .await
        .assert_redirect();

    settle(nano).await
}

async fn answer(app: &Application, user: &User, nano: &Nano, approve: bool) -> laravel::Result<()> {
    app.post(format!("/nanos/{}/approvals", nano.id))
        .acting_as(user)
        .json(json!({
            "message_id": Transcript::load(nano).await?.latest_reply(),
            "calls": waiting_calls(nano).await?,
            "approve": approve,
        }))
        .await
        .assert_redirect();

    settle(nano).await
}

/// The nano's latest run.
async fn run(nano: &Nano) -> laravel::Result<Run> {
    Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .order_by(Run::id.desc())
        .first_or_fail()
        .await
}

/// The chat as the page gets it.
async fn chat(nano: &Nano) -> laravel::Result<serde_json::Value> {
    Ok(serde_json::to_value(chats::load(nano, owner(nano).await?).await?)?)
}

async fn statuses(nano: &Nano) -> laravel::Result<Vec<RunStatus>> {
    let runs = Run::query()
        .filter(Run::nano_id.eq(nano.id))
        .order_by(Run::id.asc())
        .get()
        .await?;

    Ok(runs.into_iter().map(|run| run.status).collect())
}

async fn nano(trusted: bool) -> laravel::Result<(User, Nano)> {
    let user = User::factory().create().await?;
    let factory = Nano::factory().of(&user);
    let nano = if trusted { factory.trusted() } else { factory }.create().await?;

    open_conversation(&nano).await?;

    Ok((user, nano))
}

fn asks_to_list_files() -> Reply {
    Reply::call("run_command", json!({ "command": "ls" }))
}

async fn waiting_calls(nano: &Nano) -> laravel::Result<Vec<String>> {
    let approvals = Transcript::load(nano).await?.pending_approvals();

    Ok(approvals.into_iter().map(|approval| approval.id).collect())
}

#[laravel::test]
async fn a_user_hires_a_nano(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.post("/nanos")
        .acting_as(&user)
        .json(json!({ "space_id": space_of(&user), "name": "Pip", "job": "Sort my notes." }))
        .await
        .assert_redirect();

    let nano = Nano::query().first_or_fail().await?;

    assert_eq!((nano.creator_id, nano.name.as_str()), (user.id, "Pip"));

    Ok(())
}

#[laravel::test]
async fn other_people_cannot_reach_a_nano(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano(true).await?;
    let stranger = User::factory().create().await?;
    let fake = NanoAgent::fake().prevent_stray_prompts();
    let url = format!("/nanos/{}", nano.id);

    app.get(&url).acting_as(&stranger).await.assert_not_found();
    app.delete(&url).acting_as(&stranger).await.assert_not_found();
    app.patch(&url)
        .acting_as(&stranger)
        .json(json!({ "name": "Mine", "seen": nano.name, "approval_mode": "never" }))
        .await
        .assert_not_found();
    app.post(format!("{url}/messages"))
        .acting_as(&stranger)
        .json(json!({ "message": "hi" }))
        .await
        .assert_not_found();
    app.post(format!("{url}/approvals"))
        .acting_as(&stranger)
        .json(json!({ "message_id": 1, "calls": ["x"], "approve": true }))
        .await
        .assert_not_found();
    app.post(format!("{url}/stop"))
        .acting_as(&stranger)
        .await
        .assert_not_found();
    app.post(format!("{url}/archive"))
        .acting_as(&stranger)
        .await
        .assert_not_found();
    app.delete(format!("{url}/archive"))
        .acting_as(&stranger)
        .await
        .assert_not_found();

    let kept = Nano::find_or_fail(nano.id).await?;

    assert_eq!(kept.name, nano.name);
    assert!(kept.archived_at.is_none());

    fake.assert_not_prompted();

    Ok(())
}

#[laravel::test]
async fn a_reply_is_kept(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(false).await?;
    let _fake = NanoAgent::fake().reply("Hello there.").prevent_stray_prompts();

    send(&app, &user, &nano, "Hi").await?;

    app.get(format!("/nanos/{}", nano.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("Nanos/Show")
        .has_count("chat.entries", 2)
        .equals("chat.entries.1.text", "Hello there.")
        .equals("crew.0.preview", "Hello there.")
        .equals("crew.0.status", "ready")
        .missing("nano.sandbox");

    assert_eq!(statuses(&nano).await?, [RunStatus::Completed]);

    Ok(())
}

#[laravel::test]
async fn the_list_knows_when_each_nano_was_last_used(app: Application) -> laravel::Result<()> {
    let [hired, written, queued] = ["2026-12-28T08:00:00Z", "2026-12-28T09:00:00Z", "2026-12-28T10:00:00Z"]
        .map(|time| time.parse::<Timestamp>().expect("a time"));
    app.travel_to(hired);
    let (user, used) = nano(false).await?;
    let waiting = Nano::factory().of(&user).create().await?;
    Nano::factory().of(&user).create().await?;
    let _fake = NanoAgent::fake().reply("Hello there.").prevent_stray_prompts();

    app.travel_to(written);
    send(&app, &user, &used, "Hi").await?;

    // Its nano hasn't read this one yet...
    app.travel_to(queued);
    create!(Run {
        nano: &waiting,
        room: Room::MAIN,
        user_id: user.id,
        trigger: Trigger::Message,
        status: RunStatus::Queued,
        prompt: "Look",
        prompt_saved: false,
        attempts: 0_u32,
    })
    .await?;

    app.get("/")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("crew.0.used_at", written)
        .equals("crew.1.used_at", queued)
        .equals("crew.2.used_at", hired);

    Ok(())
}

#[laravel::test]
async fn only_the_owner_hears_about_changes(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(false).await?;
    let _fake = NanoAgent::fake().reply("Hello there.").prevent_stray_prompts();
    let mut events = laravel::resolve::<Feed>().await?.subscribe();

    send(&app, &user, &nano, "Hi").await?;

    let first = events.try_recv().expect("an event");

    assert_eq!(first.audience, Audience::Space(space_of(&user)));
    assert!(matches!(first.event, FeedEvent::Changed { nano_id } if nano_id == nano.id));

    Ok(())
}

#[laravel::test]
async fn commands_wait_for_approval(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(false).await?;
    let sandbox = app.swap(Sandbox::fake());
    let fake = NanoAgent::fake().script([asks_to_list_files()]).prevent_stray_prompts();

    send(&app, &user, &nano, "What's there?").await?;

    assert!(sandbox.commands().is_empty());
    assert_eq!(statuses(&nano).await?, [RunStatus::Waiting]);

    app.post(format!("/nanos/{}/approvals", nano.id))
        .acting_as(&user)
        .json(json!({
            "message_id": Transcript::load(&nano).await?.latest_reply(),
            "calls": ["some-other-call"],
            "approve": true,
        }))
        .await
        .assert_status(409);

    assert!(sandbox.commands().is_empty());

    drop(fake);
    let _fake = NanoAgent::fake().reply("One file.").prevent_stray_prompts();

    answer(&app, &user, &nano, true).await?;

    assert_eq!(sandbox.commands(), ["ls"]);
    assert_eq!(statuses(&nano).await?, [RunStatus::Completed]);
    assert_eq!(chat(&nano).await?["entries"][2]["text"], "One file.");

    Ok(())
}

#[laravel::test]
async fn archiving_declines_a_command_that_waits_for_approval(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(false).await?;
    let sandbox = app.swap(Sandbox::fake());
    let _fake = NanoAgent::fake().script([asks_to_list_files()]).prevent_stray_prompts();

    send(&app, &user, &nano, "What's there?").await?;
    app.post(format!("/nanos/{}/archive", nano.id))
        .acting_as(&user)
        .await
        .assert_redirect();

    let chat = chat(&nano).await?;
    let call = &chat["entries"][1];

    assert_eq!((&call["denied"], &call["failed"]), (&json!(true), &json!(false)));
    assert_eq!(chat["cards"], json!([]));
    assert!(sandbox.commands().is_empty());

    Ok(())
}

#[laravel::test]
async fn a_rejected_command_never_runs(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(false).await?;
    let sandbox = app.swap(Sandbox::fake());
    let fake = NanoAgent::fake().script([asks_to_list_files()]).prevent_stray_prompts();

    send(&app, &user, &nano, "What's there?").await?;

    drop(fake);
    let _fake = NanoAgent::fake().reply("Understood.").prevent_stray_prompts();

    answer(&app, &user, &nano, false).await?;

    assert!(sandbox.commands().is_empty());
    assert_eq!(chat(&nano).await?["entries"][1]["denied"], true);

    Ok(())
}

#[laravel::test]
async fn a_trusted_nano_runs_commands_and_remembers(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(true).await?;
    let sandbox = app.swap(Sandbox::fake());
    let _fake = NanoAgent::fake()
        .script([
            asks_to_list_files(),
            Reply::call("remember", json!({ "fact": "The workspace has one file." })),
            Reply::text("Done."),
        ])
        .prevent_stray_prompts();

    send(&app, &user, &nano, "Look around").await?;

    assert_eq!(sandbox.commands(), ["ls"]);
    assert_eq!(memories::own(&nano).await?[0].text, "The workspace has one file.");

    Ok(())
}

#[laravel::test]
async fn a_failed_run_says_so_and_the_next_one_starts(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(false).await?;
    // A prompt with no reply lined up fails, like a provider that is down...
    let fake = NanoAgent::fake().prevent_stray_prompts();

    send(&app, &user, &nano, "Hi").await?;

    assert_eq!(statuses(&nano).await?, [RunStatus::Failed]);
    assert!(chat(&nano).await?["error"].is_string());

    drop(fake);
    let _fake = NanoAgent::fake().reply("Hello.").prevent_stray_prompts();

    send(&app, &user, &nano, "Hi again").await?;

    assert_eq!(statuses(&nano).await?, [RunStatus::Failed, RunStatus::Completed]);
    assert!(chat(&nano).await?["error"].is_null());

    Ok(())
}

#[laravel::test]
async fn a_run_cut_off_by_a_restart_carries_on(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(false).await?;
    let fake = NanoAgent::fake().script([asks_to_list_files()]).prevent_stray_prompts();

    send(&app, &user, &nano, "What's there?").await?;
    drop(fake);

    // A crash leaves the call unanswered and the run still marked as running...
    db::table("agent_conversation_messages")
        .filter(db::col("role").eq("assistant"))
        .update(db::values! { status: "completed" })
        .await?;
    db::table("runs")
        .update(db::values! { status: "running", waits_in: None::<u64> })
        .await?;

    let _fake = NanoAgent::fake().reply("Back again.").prevent_stray_prompts();

    app.tick("recover-runs").await?;
    settle(&nano).await?;

    let chat = chat(&nano).await?;

    assert_eq!(statuses(&nano).await?, [RunStatus::Completed]);
    assert_eq!(chat["entries"][1]["denied"], true);
    assert_eq!(chat["entries"][2]["trigger"], "recovery");
    assert_eq!(chat["entries"][3]["text"], "Back again.");

    Ok(())
}

#[laravel::test]
async fn a_run_that_keeps_getting_cut_off_is_given_up_on(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano(false).await?;
    let fake = NanoAgent::fake().prevent_stray_prompts();

    create!(Run {
        nano: &nano,
        room: Room::MAIN,
        user_id: nano.creator_id,
        trigger: Trigger::Message,
        status: RunStatus::Running,
        prompt: "Hi",
        prompt_saved: false,
        attempts: 3,
    })
    .await?;

    app.tick("recover-runs").await?;
    settle(&nano).await?;

    assert_eq!(statuses(&nano).await?, [RunStatus::Failed]);
    fake.assert_not_prompted();

    Ok(())
}

#[laravel::test]
async fn stopping_ends_the_run(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(true).await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let _fake = NanoAgent::fake().script([asks_to_list_files()]).prevent_stray_prompts();

    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Look around").await?;

    while chat(&nano).await?["entries"][1].is_null() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    app.post(format!("/nanos/{}/stop", nano.id))
        .acting_as(&user)
        .await
        .assert_redirect();
    settle(&nano).await?;

    assert_eq!(statuses(&nano).await?, [RunStatus::Stopped]);
    assert!(sandbox.was_interrupted());

    Ok(())
}

#[laravel::test]
async fn a_stop_sent_right_after_a_message_counts(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano(true).await?;
    let sandbox = app.swap(Sandbox::fake());
    let _fake = NanoAgent::fake()
        .script([asks_to_list_files(), Reply::text("Done.")])
        .prevent_stray_prompts();

    let run = runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Look around").await?;
    laravel::resolve::<Runner>().await?.stop(nano.id, run.id);
    settle(&nano).await?;

    assert_eq!(statuses(&nano).await?, [RunStatus::Stopped]);
    assert!(sandbox.commands().is_empty());

    Ok(())
}

#[laravel::test]
async fn an_approval_is_used_up_before_its_command_runs(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(false).await?;
    let fake = NanoAgent::fake().script([asks_to_list_files()]).prevent_stray_prompts();

    send(&app, &user, &nano, "What's there?").await?;
    drop(fake);

    app.swap(Sandbox::fake_that_never_finishes());
    let fake = NanoAgent::fake().prevent_stray_prompts();
    let calls = waiting_calls(&nano).await?;

    let message = Transcript::load(&nano).await?.latest_reply().expect("a message");

    assert!(runs::answer(&nano, owner(&nano).await?, message, &calls, true).await?);
    assert!(
        !runs::answer(&nano, owner(&nano).await?, message, &calls, true).await?,
        "a second answer counted"
    );

    while run(&nano).await?.approved.is_some() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    assert!(chat(&nano).await?["cards"].as_array().is_some_and(Vec::is_empty));

    laravel::resolve::<Runner>().await?.stop(nano.id, run(&nano).await?.id);
    settle(&nano).await?;
    drop(fake);

    // The server died during the command. Nobody has approved running it again...
    let sandbox = app.swap(Sandbox::fake());
    db::table("runs").update(db::values! { status: "running" }).await?;
    let _fake = NanoAgent::fake().reply("Back again.").prevent_stray_prompts();

    app.tick("recover-runs").await?;
    settle(&nano).await?;

    assert!(sandbox.commands().is_empty());
    assert_eq!(statuses(&nano).await?, [RunStatus::Completed]);

    Ok(())
}

#[laravel::test]
async fn a_message_shows_once_while_the_nano_thinks(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano(true).await?;
    app.swap(Sandbox::fake_that_never_finishes());
    let _fake = NanoAgent::fake().script([asks_to_list_files()]).prevent_stray_prompts();

    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Look around").await?;

    while !run(&nano).await?.prompt_saved {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }

    let chat = chat(&nano).await?;

    assert_eq!(chat["entries"][0]["text"], "Look around");
    assert_eq!(chat["queued"].as_array().map(Vec::len), Some(0));

    laravel::resolve::<Runner>().await?.stop(nano.id, run(&nano).await?.id);
    settle(&nano).await
}

#[laravel::test]
async fn nothing_starts_while_a_nano_is_held(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(false).await?;
    let fake = NanoAgent::fake().prevent_stray_prompts();
    let runner = laravel::resolve::<Runner>().await?;
    let held = runner.reserve(nano.id).expect("a free nano");

    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Hi").await?;

    app.delete(format!("/nanos/{}", nano.id))
        .acting_as(&user)
        .await
        .assert_status(409);

    assert_eq!(statuses(&nano).await?, [RunStatus::Queued]);
    fake.assert_not_prompted();

    drop(held);
    assert!(!runner.is_active(nano.id));

    Ok(())
}

#[laravel::test]
async fn guests_get_no_feed(app: Application) {
    app.get("/feed").await.assert_status(401);
}

#[laravel::test]
async fn deleting_a_nano_removes_its_conversation(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = hire(
        &user,
        space_of(&user),
        Profile {
            name: "Pip".to_owned(),
            ..Profile::default()
        },
    )
    .await?;
    app.swap(Sandbox::fake());

    app.delete(format!("/nanos/{}", nano.id))
        .acting_as(&user)
        .await
        .assert_redirect_to("/");

    assert_eq!(Nano::query().count().await?, 0);
    assert_eq!(db::table("agent_conversations").count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_deletion_finishes_after_the_page_is_closed(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(true).await?;
    let sandbox = app.swap(Sandbox::fake());
    let runner = laravel::resolve::<Runner>().await?;

    let removal = sandbox.hold_removals().await;

    let request = async {
        app.delete(format!("/nanos/{}", nano.id)).acting_as(&user).await;
        panic!("the page stayed open");
    };
    let started = async {
        while !runner.is_active(nano.id) {
            tokio::task::yield_now().await;
        }
    };

    // Whichever is first drops the other, as a closed page drops its request...
    tokio::select! {
        () = started => {}
        () = request => {}
    }
    assert!(Nano::find(nano.id).await?.is_some());
    drop(removal);
    settle(&nano).await?;

    assert!(Nano::find(nano.id).await?.is_none());
    assert!(sandbox.start(&nano.sandbox).await.is_err());

    Ok(())
}

#[laravel::test]
async fn a_computer_that_could_not_be_removed_is_removed_later(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(true).await?;
    let sandbox = app.swap(Sandbox::fake());
    sandbox.start(&nano.sandbox).await?;
    sandbox.refuse_removals(true);

    app.delete(format!("/nanos/{}", nano.id))
        .acting_as(&user)
        .await
        .assert_redirect_to("/");
    remove_leftover_computers(laravel::resolve().await?).await?;

    assert!(Nano::find(nano.id).await?.is_none());
    assert_eq!(Computer::query().first_or_fail().await?.sandbox, nano.sandbox);
    assert!(sandbox.is_running(&nano.sandbox).await?);

    sandbox.refuse_removals(false);
    remove_leftover_computers(laravel::resolve().await?).await?;

    assert_eq!(Computer::query().count().await?, 0);
    assert!(!sandbox.is_running(&nano.sandbox).await?);

    Ok(())
}

#[laravel::test]
async fn a_nano_that_could_not_be_deleted_keeps_working(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(true).await?;
    let sandbox = app.swap(Sandbox::fake());

    db::query!("CREATE TRIGGER keep BEFORE DELETE ON nanos BEGIN SELECT RAISE(ABORT, 'no'); END")
        .statement()
        .await?;
    app.delete(format!("/nanos/{}", nano.id))
        .acting_as(&user)
        .await
        .assert_status(500);

    assert!(Nano::find(nano.id).await?.is_some());
    assert!(sandbox.start(&nano.sandbox).await.is_ok());

    Ok(())
}

#[laravel::test]
async fn nothing_is_read_that_nobody_asked_for(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;
    open_conversation(&nano).await?;
    let page = app
        .get(format!("/nanos/{}", nano.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia();
    let asked: Arc<Mutex<Vec<String>>> = Arc::default();
    let heard = asked.clone();
    db::listen(move |query| heard.lock().expect("lock").push(query.sql.to_string()));
    let reads_chats = || {
        let asked = std::mem::take(&mut *asked.lock().expect("lock"));
        assert!(!asked.is_empty());

        asked.iter().any(|sql| sql.contains("agent_conversation_messages"))
    };

    page.reload_only(&["memories"]).await.has("memories").missing("crew");
    assert!(!reads_chats());

    // A save doesn't load the page it was sent from...
    app.put("/settings/timezone")
        .acting_as(&user)
        .json(json!({ "timezone": "Europe/Helsinki" }))
        .await
        .assert_redirect();
    assert!(!reads_chats());

    page.reload_only(&["crew"]).await.has_count("crew", 1);
    assert!(reads_chats());

    Ok(())
}
