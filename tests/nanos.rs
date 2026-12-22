use app::actions::nanos::{hire, open_conversation};
use app::actions::transcripts::Transcript;
use app::ai::NanoAgent;
use app::models::{Nano, User};
use app::services::sandbox::Sandbox;
use app::services::turns::Turns;
use laravel::ai::{Agent, Reply};
use laravel::db;
use laravel::testing::prelude::*;

async fn nano(trusted: bool) -> laravel::Result<(User, Nano)> {
    let user = User::factory().create().await?;
    let factory = Nano::factory().for_(Nano::user, &user);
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
        .json(json!({ "name": "Pip", "job": "Sort my notes." }))
        .await
        .assert_redirect();

    let nano = Nano::query().first_or_fail().await?;

    assert_eq!((nano.user_id, nano.name.as_str()), (user.id, "Pip"));
    assert!(!nano.auto_approve);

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
    app.put(&url)
        .acting_as(&stranger)
        .json(json!({ "name": "Mine", "job": "Now", "memory": "", "auto_approve": true }))
        .await
        .assert_not_found();
    app.post(format!("{url}/messages"))
        .acting_as(&stranger)
        .json(json!({ "message": "hi" }))
        .await
        .assert_not_found();
    app.post(format!("{url}/approvals"))
        .acting_as(&stranger)
        .json(json!({ "calls": ["x"], "approve": true }))
        .await
        .assert_not_found();

    fake.assert_not_prompted();

    Ok(())
}

#[laravel::test]
async fn a_reply_is_streamed_and_kept(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(false).await?;
    let _fake = NanoAgent::fake().reply("Hello there.").prevent_stray_prompts();

    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(&user)
        .json(json!({ "message": "Hi" }))
        .await
        .assert_ok()
        .assert_see("Hello there.")
        .assert_see("event: done");

    app.get(format!("/nanos/{}", nano.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("Nanos/Show")
        .has_count("entries", 2)
        .equals("entries.1.text", "Hello there.")
        .missing("nano.sandbox");

    Ok(())
}

#[laravel::test]
async fn commands_wait_for_approval(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(false).await?;
    let sandbox = app.swap(Sandbox::fake());
    let fake = NanoAgent::fake().script([asks_to_list_files()]).prevent_stray_prompts();
    let url = format!("/nanos/{}", nano.id);

    app.post(format!("{url}/messages"))
        .acting_as(&user)
        .json(json!({ "message": "What's there?" }))
        .await
        .assert_ok()
        .assert_see("event: approval");

    assert!(sandbox.commands().is_empty());

    app.post(format!("{url}/messages"))
        .acting_as(&user)
        .json(json!({ "message": "Hello?" }))
        .await
        .assert_status(409);
    app.post(format!("{url}/approvals"))
        .acting_as(&user)
        .json(json!({ "calls": ["some-other-call"], "approve": true }))
        .await
        .assert_status(409);

    assert!(sandbox.commands().is_empty());

    let calls = waiting_calls(&nano).await?;
    drop(fake);

    let _fake = NanoAgent::fake().reply("One file.").prevent_stray_prompts();

    app.post(format!("{url}/approvals"))
        .acting_as(&user)
        .json(json!({ "calls": calls, "approve": true }))
        .await
        .assert_ok()
        .assert_see("One file.");

    assert_eq!(sandbox.commands(), ["ls"]);
    assert!(waiting_calls(&nano).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn a_rejected_command_never_runs(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(false).await?;
    let sandbox = app.swap(Sandbox::fake());
    let fake = NanoAgent::fake().script([asks_to_list_files()]).prevent_stray_prompts();
    let url = format!("/nanos/{}", nano.id);

    app.post(format!("{url}/messages"))
        .acting_as(&user)
        .json(json!({ "message": "What's there?" }))
        .await
        .assert_ok();

    let calls = waiting_calls(&nano).await?;
    drop(fake);

    let _fake = NanoAgent::fake().reply("Understood.").prevent_stray_prompts();

    app.post(format!("{url}/approvals"))
        .acting_as(&user)
        .json(json!({ "calls": calls, "approve": false }))
        .await
        .assert_ok()
        .assert_see("Understood.");

    assert!(sandbox.commands().is_empty());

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

    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(&user)
        .json(json!({ "message": "Look around" }))
        .await
        .assert_ok()
        .assert_see("Done.");

    assert_eq!(sandbox.commands(), ["ls"]);
    assert_eq!(
        Nano::find_or_fail(nano.id).await?.memory,
        "- The workspace has one file."
    );

    Ok(())
}

#[laravel::test]
async fn a_busy_nano_turns_messages_away(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(false).await?;
    let _turn = laravel::resolve::<Turns>().await?.begin(nano.id)?;

    app.post(format!("/nanos/{}/messages", nano.id))
        .acting_as(&user)
        .json(json!({ "message": "Hi" }))
        .await
        .assert_status(409);

    Ok(())
}

#[laravel::test]
async fn a_call_cut_off_by_a_restart_is_settled(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(false).await?;
    let fake = NanoAgent::fake().script([asks_to_list_files()]).prevent_stray_prompts();
    let url = format!("/nanos/{}/messages", nano.id);

    app.post(&url)
        .acting_as(&user)
        .json(json!({ "message": "What's there?" }))
        .await
        .assert_ok();
    drop(fake);

    // A crash leaves the call unanswered, but not waiting on anyone...
    db::table("agent_conversation_messages")
        .filter(db::col("role").eq("assistant"))
        .update(db::values! { status: "completed" })
        .await?;

    let _fake = NanoAgent::fake().reply("Back again.").prevent_stray_prompts();

    app.post(&url)
        .acting_as(&user)
        .json(json!({ "message": "Still there?" }))
        .await
        .assert_ok()
        .assert_see("Back again.");

    app.get(format!("/nanos/{}", nano.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("entries.1.failed", true);

    Ok(())
}

#[laravel::test]
async fn deleting_a_nano_removes_its_conversation(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = hire(&user, "Pip", "Sort my notes.").await?;
    app.swap(Sandbox::fake());

    app.delete(format!("/nanos/{}", nano.id))
        .acting_as(&user)
        .await
        .assert_redirect_to("/");

    assert_eq!(Nano::query().count().await?, 0);
    assert_eq!(db::table("agent_conversations").count().await?, 0);

    Ok(())
}
