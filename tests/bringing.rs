//! Bringing nanos' files over from the computers they had before a switch.

use std::time::Duration;

use app::actions::nanos::open_conversation;
use app::actions::{chats, nano_choices, runs};
use app::ai::NanoAgent;
use app::models::{ApprovalMode, Computer, Did, Nano, Place, Run, RunStatus, Trigger, User};
use app::services::feed::{Audience, Feed, FeedEvent};
use app::services::runner::Runner;
use app::services::sandbox::Sandbox;
use app::testing::{is_logged, join};
use laravel::ai::{Agent, Reply};
use laravel::http::client;
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

/// A nano with a file on this machine, after nanos moved to Railway.
async fn moved(app: &Application, sandbox: &Sandbox, owner: &User) -> laravel::Result<Nano> {
    let nano = Nano::factory().of(owner).create().await?;
    sandbox.write_file(&nano.sandbox, "a.txt", b"old").await?;
    choose(app, owner, "railway").await.assert_redirect();

    Ok(nano)
}

/// Choose a place while every nano rests, and wait until the switch has let go of them.
async fn choose(app: &Application, owner: &User, place: &str) -> TestResponse {
    rest().await;

    let response = app
        .put("/settings/computers")
        .acting_as(owner)
        .json(json!({ "place": place }))
        .await;

    rest().await;
    response
}

async fn rest() {
    let runner = laravel::resolve::<Runner>().await.expect("a runner");

    for nano in Nano::query().get().await.expect("the nanos") {
        for _ in 0..500 {
            if !runner.is_active(nano.id) {
                break;
            }

            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }
}

async fn bring(app: &Application, owner: &User, nano: &Nano) -> TestResponse {
    app.post(format!("/nanos/{}/computer/files", nano.id))
        .acting_as(owner)
        .await
}

/// Wait until everything that was asked for is brought over, or wasn't.
async fn done(sandbox: &Sandbox) {
    for _ in 0..6000 {
        if !sandbox.is_bringing_any() {
            return;
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("files are still being brought over");
}

/// What the Computer panel says about the files from before.
async fn before(app: &Application, owner: &User, nano: &Nano) -> serde_json::Value {
    let page = app.get(format!("/nanos/{}", nano.id)).acting_as(owner).await;
    let page = page.assert_inertia().reload_only(&["computer"]).await;

    page.prop("computer.before").cloned().unwrap_or_default()
}

#[laravel::test]
async fn files_from_before_come_along_when_the_owner_says_so(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let owner = User::factory().create().await?;
    let nano = moved(&app, &sandbox, &owner).await?;

    app.post("/settings/computers/local/files")
        .acting_as(&owner)
        .await
        .assert_redirect();
    done(&sandbox).await;

    assert_eq!(sandbox.read_file(&nano.sandbox, "a.txt", 10).await?, b"old");
    app.get("/settings/computers")
        .acting_as(&owner)
        .await
        .assert_inertia()
        .equals("places.0.computers", 1)
        .equals(
            "places.0.files",
            json!({ "waiting": 0, "moving": 0, "done": 1, "gone": 0, "problem": null }),
        )
        .equals("places.1.files", json!(null));

    // There's nothing left to bring, until nanos have worked there again...
    bring(&app, &owner, &nano).await.assert_invalid(&["computer"]);
    choose(&app, &owner, "local").await.assert_redirect();
    assert_eq!(sandbox.read_file(&nano.sandbox, "a.txt", 10).await?, b"old");
    choose(&app, &owner, "railway").await.assert_redirect();
    assert_eq!(before(&app, &owner, &nano).await["state"], "waiting");
    bring(&app, &owner, &nano).await.assert_redirect();
    done(&sandbox).await;
    assert!(is_logged(Did::PlaceFilesBrought).await?);

    Ok(())
}

#[laravel::test]
async fn newer_files_are_never_replaced(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let owner = User::factory().create().await?;
    let nano = moved(&app, &sandbox, &owner).await?;
    sandbox.write_file(&nano.sandbox, "a.txt", b"new").await?;

    bring(&app, &owner, &nano).await.assert_redirect();
    done(&sandbox).await;

    assert_eq!(sandbox.read_file(&nano.sandbox, "a.txt", 10).await?, b"new");
    assert_eq!(
        sandbox
            .read_file(&nano.sandbox, "files-from-this-machine/a.txt", 10)
            .await?,
        b"old"
    );
    assert_eq!(
        before(&app, &owner, &nano).await,
        json!({
            "state": "done",
            "computers": [{
                "place": "local",
                "name": "This machine",
                "brought": "files",
                "folder": "files-from-this-machine",
            }],
            "problem": null,
        })
    );

    // Whoever throws the new computer away may want to be rid of them, so nobody just gets them back...
    app.delete(format!("/nanos/{}/computer", nano.id))
        .acting_as(&owner)
        .await
        .assert_redirect();
    rest().await;
    bring(&app, &owner, &nano).await.assert_invalid(&["computer"]);
    assert!(sandbox.list_files(&nano.sandbox, "").await?.entries.is_empty());

    // It takes a switch there and back...
    choose(&app, &owner, "local").await.assert_redirect();
    choose(&app, &owner, "railway").await.assert_redirect();
    bring(&app, &owner, &nano).await.assert_redirect();
    done(&sandbox).await;
    assert_eq!(sandbox.read_file(&nano.sandbox, "a.txt", 10).await?, b"old");

    Ok(())
}

#[laravel::test]
async fn what_a_provider_says_is_only_for_whoever_runs_the_install(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let owner = User::factory().create().await?;
    let ann = User::factory().create().await?;
    let nano = moved(&app, &sandbox, &owner).await?;
    join(&ann, nano.space_id).await?;

    sandbox.break_down(Place::Local, true);
    bring(&app, &ann, &nano).await.assert_redirect();
    done(&sandbox).await;
    for (person, is_told) in [(&ann, false), (&owner, true)] {
        let problem = before(&app, person, &nano).await["problem"].to_string();
        assert_eq!(problem.contains("nobody answers"), is_told, "{problem}");
        assert_eq!(problem.contains("couldn't be brought over"), !is_told, "{problem}");
    }

    // The same goes for the computer it has now...
    sandbox.break_down(Place::Railway, true);
    rest().await;
    for (person, is_told) in [(&ann, false), (&owner, true)] {
        let refused = app
            .put(format!("/nanos/{}/computer", nano.id))
            .acting_as(person)
            .header("X-Inertia", "true")
            .json(json!({ "on": true }))
            .await;
        refused.assert_status(422);
        assert_eq!(refused.text().contains("nobody answers"), is_told, "{}", refused.text());

        let file = app
            .get(format!("/nanos/{}/files?path=a.txt", nano.id))
            .acting_as(person)
            .await;
        assert!(is_told || !file.text().contains("nobody answers"), "{}", file.text());
    }

    // What the nano hears, it may repeat to everyone...
    let _fake = NanoAgent::fake()
        .script([
            Reply::call("run_command", json!({ "command": "ls" })),
            Reply::text("It's off."),
        ])
        .prevent_stray_prompts();
    nano_choices::set_mode(&nano, &owner, Some(ApprovalMode::Never)).await?;
    open_conversation(&nano).await?;
    let run = runs::enqueue(&nano, &owner, Trigger::Message, "List them").await?;
    rest().await;
    let run = Run::find_or_fail(run.id).await?;
    assert_eq!(run.status, RunStatus::Completed, "{:?}", run.error);
    let chat = serde_json::to_string(&chats::load(&nano, &owner).await?)?;
    assert!(chat.contains("The computer isn't available."), "{chat}");
    assert!(!chat.contains("nobody answers"), "{chat}");

    Ok(())
}

#[laravel::test]
async fn someone_alone_in_their_space_does_not_hear_what_a_provider_says(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let owner = User::factory().create().await?;
    let cat = User::factory().create().await?;
    moved(&app, &sandbox, &owner).await?;
    let nano = Nano::factory().of(&cat).create().await?;
    nano_choices::set_mode(&nano, &cat, Some(ApprovalMode::Never)).await?;
    open_conversation(&nano).await?;
    sandbox.break_down(Place::Railway, true);

    let _fake = NanoAgent::fake()
        .script([
            Reply::call("run_command", json!({ "command": "ls" })),
            Reply::text("It's off."),
        ])
        .prevent_stray_prompts();
    let run = runs::enqueue(&nano, &cat, Trigger::Message, "List them").await?;
    rest().await;

    let run = Run::find_or_fail(run.id).await?;
    assert_eq!(run.status, RunStatus::Completed, "{:?}", run.error);
    let chat = serde_json::to_string(&chats::load(&nano, &cat).await?)?;
    assert!(chat.contains("in the nano's Computer panel."), "{chat}");
    assert!(!chat.contains("nobody answers"), "{chat}");

    Ok(())
}

#[laravel::test]
async fn a_copy_that_fails_says_why_and_can_be_tried_again(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let runner = laravel::resolve::<Runner>().await?;
    let owner = User::factory().create().await?;
    let nano = moved(&app, &sandbox, &owner).await?;

    sandbox.break_down(Place::Local, true);
    bring(&app, &owner, &nano).await.assert_redirect();
    done(&sandbox).await;
    let told = before(&app, &owner, &nano).await;
    assert_eq!(told["state"], "waiting");
    assert!(
        told["problem"]
            .as_str()
            .is_some_and(|problem| problem.contains("nobody answers"))
    );
    assert!(sandbox.list_files(&nano.sandbox, "").await?.entries.is_empty());
    sandbox.break_down(Place::Local, false);

    // Its files could change while it works, so this waits...
    let worker = runner.reserve(nano.id).expect("the nano is idle");
    bring(&app, &owner, &nano).await.assert_redirect();
    assert_eq!(before(&app, &owner, &nano).await["state"], "in_line");
    assert!(sandbox.list_files(&nano.sandbox, "").await?.entries.is_empty());
    drop(worker);
    done(&sandbox).await;
    assert_eq!(sandbox.read_file(&nano.sandbox, "a.txt", 10).await?, b"old");

    Ok(())
}

#[laravel::test]
async fn nothing_moves_or_goes_away_meanwhile(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let owner = User::factory().create().await?;
    let nano = moved(&app, &sandbox, &owner).await?;
    let bringing = sandbox.start_bringing(Place::Local, &nano.sandbox);

    choose(&app, &owner, "local").await.assert_invalid(&["place"]);
    app.delete("/settings/computers/local/key")
        .acting_as(&owner)
        .await
        .assert_not_found();
    app.delete("/settings/computers/local")
        .acting_as(&owner)
        .await
        .assert_invalid(&["place"]);
    bring(&app, &owner, &nano).await.assert_invalid(&["computer"]);
    bringing.as_ref().expect("it's the first").start();
    assert_eq!(before(&app, &owner, &nano).await["state"], "moving");

    drop(bringing);
    choose(&app, &owner, "local").await.assert_redirect();

    Ok(())
}

#[laravel::test]
async fn only_its_owner_brings_a_nanos_files_over(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let owner = User::factory().create().await?;
    let nano = moved(&app, &sandbox, &owner).await?;
    let stranger = User::factory().create().await?;

    bring(&app, &stranger, &nano).await.assert_not_found();
    app.post("/settings/computers/local/files")
        .acting_as(&stranger)
        .await
        .assert_not_found();
    assert!(!sandbox.is_bringing_any());

    // Whoever runs the install brings everyone's...
    let theirs = Nano::factory().of(&stranger).create().await?;
    choose(&app, &owner, "local").await.assert_redirect();
    sandbox.write_file(&theirs.sandbox, "b.txt", b"theirs").await?;
    choose(&app, &owner, "railway").await.assert_redirect();
    app.post("/settings/computers/local/files")
        .acting_as(&owner)
        .await
        .assert_redirect();
    done(&sandbox).await;
    assert_eq!(before(&app, &stranger, &theirs).await["state"], "done");

    Ok(())
}

#[laravel::test]
async fn files_can_come_along_again_after_a_move_to_another_account(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let owner = User::factory().create().await?;
    let save_key = async |environment: &str| {
        let _http = client::fake()
            .with(
                "backboard.railway.com/*",
                json!({ "data": { "projectToken": { "environmentId": environment } } }),
            )
            .prevent_stray_requests();

        app.put("/settings/computers/railway/key")
            .acting_as(&owner)
            .json(json!({ "key": "a-railway-token-1234", "forget": true }))
            .await
    };
    save_key("one").await.assert_redirect();
    let nano = moved(&app, &sandbox, &owner).await?;
    bring(&app, &owner, &nano).await.assert_redirect();
    done(&sandbox).await;
    rest().await;
    assert_eq!(before(&app, &owner, &nano).await["state"], "done");

    // Not while files are on their way...
    let bringing = sandbox.start_bringing(Place::Local, "another");
    save_key("two").await.assert_invalid(&["account"]);
    drop(bringing);

    save_key("two").await.assert_redirect();
    assert_eq!(before(&app, &owner, &nano).await["state"], "waiting");

    Ok(())
}

#[laravel::test]
async fn an_old_computer_that_is_gone_brings_nothing(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let owner = User::factory().create().await?;
    let nano = moved(&app, &sandbox, &owner).await?;
    sandbox.lose(Place::Local);

    bring(&app, &owner, &nano).await.assert_redirect();
    done(&sandbox).await;

    let told = before(&app, &owner, &nano).await;
    assert_eq!(
        (&told["state"], &told["computers"][0]["brought"]),
        (&json!("done"), &json!("gone"))
    );
    app.get("/settings/computers")
        .acting_as(&owner)
        .await
        .assert_inertia()
        .equals(
            "places.0.files",
            json!({ "waiting": 0, "moving": 0, "done": 0, "gone": 1, "problem": null }),
        );

    Ok(())
}

#[laravel::test]
async fn a_key_stays_while_files_come_from_its_place(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let owner = User::factory().create().await?;
    {
        let _http = client::fake()
            .with(
                "backboard.railway.com/*",
                json!({ "data": { "projectToken": { "environmentId": "one" } } }),
            )
            .prevent_stray_requests();
        app.put("/settings/computers/railway/key")
            .acting_as(&owner)
            .json(json!({ "key": "a-railway-token-1234" }))
            .await
            .assert_redirect();
    }
    let disconnect = async || app.delete("/settings/computers/railway/key").acting_as(&owner).await;

    let bringing = sandbox.start_bringing(Place::Railway, "nanocrew-1");
    disconnect().await.assert_invalid(&["place"]);
    drop(bringing);
    disconnect().await.assert_redirect();

    Ok(())
}

#[laravel::test]
async fn a_message_sent_meanwhile_is_read_after(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let runner = laravel::resolve::<Runner>().await?;
    let owner = User::factory().create().await?;
    let nano = moved(&app, &sandbox, &owner).await?;
    sandbox.interrupt(&nano.sandbox).await?;
    // Starting the new computer takes a while...
    let held = sandbox.hold_starts().await;
    bring(&app, &owner, &nano).await.assert_redirect();

    for _ in 0..500 {
        if before(&app, &owner, &nano).await["state"] == "moving" {
            break;
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    assert!(runner.is_active(nano.id));
    let run = create!(Run {
        nano: &nano,
        user_id: owner.id,
        trigger: Trigger::Message,
        status: RunStatus::Queued,
        prompt: "Hi.",
        prompt_saved: false,
        attempts: 0,
    })
    .await?;
    runner.wake(nano.id)?;
    drop(held);
    done(&sandbox).await;

    // Without a model it can only fail, but it was looked at...
    for _ in 0..6000 {
        if Run::find_or_fail(run.id).await?.status != RunStatus::Queued {
            return Ok(());
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("nobody read it");
}

#[laravel::test]
async fn a_copy_that_a_restart_cut_off_says_so_and_leaves_nothing(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let owner = User::factory().create().await?;
    let nano = moved(&app, &sandbox, &owner).await?;
    let held = sandbox.hold_starts().await;
    bring(&app, &owner, &nano).await.assert_redirect();
    // What a server that starts now finds in the database...
    let saved = Computer::query()
        .filter(Computer::place.eq(Place::Local))
        .first_or_fail()
        .await?;
    drop(held);
    done(&sandbox).await;
    rest().await;
    update!(Computer::query().filter(Computer::id.eq(saved.id)) {
        brought: saved.brought,
        brought_to: saved.brought_to,
        bring_problem: saved.bring_problem,
        may_have_left: saved.may_have_left,
    })
    .await?;
    sandbox
        .write_file(&nano.sandbox, ".nanocrew-before/b.txt", b"half")
        .await?;

    let told = before(&app, &owner, &nano).await;
    assert_eq!(told["state"], "waiting");
    assert!(
        told["problem"]
            .as_str()
            .is_some_and(|problem| problem.contains("server stopped"))
    );

    app::actions::bringing::clear_cut_off(laravel::resolve().await?, laravel::resolve().await?).await?;
    assert!(
        sandbox
            .read_file(&nano.sandbox, ".nanocrew-before/b.txt", 10)
            .await
            .is_err()
    );
    assert_eq!(sandbox.read_file(&nano.sandbox, "a.txt", 10).await?, b"old");

    // Once is enough, or a machine that costs money would stay on for it. The next try clears up too...
    sandbox
        .write_file(&nano.sandbox, ".nanocrew-before/b.txt", b"half")
        .await?;
    app::actions::bringing::clear_cut_off(laravel::resolve().await?, laravel::resolve().await?).await?;
    assert!(
        sandbox
            .read_file(&nano.sandbox, ".nanocrew-before/b.txt", 10)
            .await
            .is_ok()
    );
    assert_eq!(before(&app, &owner, &nano).await["problem"], told["problem"]);

    Ok(())
}

#[laravel::test]
async fn anyone_in_the_space_may_bring_files_over(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let owner = User::factory().create().await?;
    let (ann, ben) = (User::factory().create().await?, User::factory().create().await?);
    let nano = Nano::factory().of(&ann).create().await?;
    sandbox.write_file(&nano.sandbox, "a.txt", b"old").await?;
    choose(&app, &owner, "railway").await.assert_redirect();

    // Running the install opens nobody's nano...
    bring(&app, &owner, &nano).await.assert_not_found();
    bring(&app, &ben, &nano).await.assert_not_found();

    join(&ben, nano.space_id).await?;
    bring(&app, &ben, &nano).await.assert_redirect();
    done(&sandbox).await;
    assert_eq!(sandbox.read_file(&nano.sandbox, "a.txt", 10).await?, b"old");
    assert_eq!(before(&app, &ann, &nano).await["state"], "done");
    assert!(is_logged(Did::FilesBrought).await?);

    Ok(())
}

#[laravel::test]
async fn whoever_runs_the_install_hears_how_it_goes(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let owner = User::factory().create().await?;
    let ann = User::factory().create().await?;
    let nano = Nano::factory().of(&ann).create().await?;
    sandbox.write_file(&nano.sandbox, "a.txt", b"old").await?;
    choose(&app, &owner, "railway").await.assert_redirect();
    let mut events = laravel::resolve::<Feed>().await?.subscribe();

    app.post("/settings/computers/local/files")
        .acting_as(&owner)
        .await
        .assert_redirect();
    done(&sandbox).await;
    rest().await;
    tokio::time::sleep(Duration::from_millis(50)).await;

    // Which nano it was is only for its space...
    let mut heard = Vec::new();
    while let Ok(told) = events.try_recv() {
        match (told.audience, told.event) {
            (Audience::Person(person), FeedEvent::SharedChanged) => heard.push(person == (&owner).into()),
            (audience, _) => assert_eq!(audience, Audience::Space(nano.space_id)),
        }
    }
    assert_eq!(heard, [true]);

    Ok(())
}
