//! Bringing nanos' files over from the computers they had before a switch.

use std::time::Duration;

use app::models::{Nano, Place, User};
use app::services::runner::Runner;
use app::services::sandbox::Sandbox;
use laravel::http::client;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;

/// A nano with a file on this machine, after nanos moved to Railway.
async fn moved(app: &Application, sandbox: &Sandbox, owner: &User) -> laravel::Result<Nano> {
    let nano = Nano::factory().for_(Nano::user, owner).create().await?;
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
    for _ in 0..500 {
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
            json!({ "waiting": 0, "moving": 0, "done": 1, "problem": null }),
        )
        .equals("places.1.files", json!(null));

    // There's nothing left to bring, until nanos have worked there again...
    bring(&app, &owner, &nano).await.assert_invalid(&["computer"]);
    choose(&app, &owner, "local").await.assert_redirect();
    assert_eq!(sandbox.read_file(&nano.sandbox, "a.txt", 10).await?, b"old");
    choose(&app, &owner, "railway").await.assert_redirect();
    bring(&app, &owner, &nano).await.assert_redirect();
    done(&sandbox).await;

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
        sandbox.read_file(&nano.sandbox, "files-from-before/a.txt", 10).await?,
        b"old"
    );
    assert_eq!(
        before(&app, &owner, &nano).await,
        json!({ "state": "done", "folders": ["files-from-before"], "problem": null })
    );

    // A new, empty computer can get them again...
    app.delete(format!("/nanos/{}/computer", nano.id))
        .acting_as(&owner)
        .await
        .assert_redirect();
    rest().await;
    bring(&app, &owner, &nano).await.assert_redirect();
    done(&sandbox).await;
    assert_eq!(sandbox.read_file(&nano.sandbox, "a.txt", 10).await?, b"old");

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

    // Its files could change while it works...
    let worker = runner.reserve(nano.id).expect("the nano is idle");
    bring(&app, &owner, &nano).await.assert_redirect();
    done(&sandbox).await;
    drop(worker);
    assert!(sandbox.list_files(&nano.sandbox, "").await?.entries.is_empty());

    bring(&app, &owner, &nano).await.assert_redirect();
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
    app.delete("/settings/computers/local")
        .acting_as(&owner)
        .await
        .assert_invalid(&["place"]);
    bring(&app, &owner, &nano).await.assert_invalid(&["computer"]);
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
    let theirs = Nano::factory().for_(Nano::user, &stranger).create().await?;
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
