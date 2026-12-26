//! The page with everything that waits for someone's OK.

use std::time::Duration;

use app::actions::nanos::open_conversation;
use app::actions::{groups, members, runs};
use app::ai::NanoAgent;
use app::models::{Nano, SpaceMember, Trigger, User};
use app::services::runner::Runner;
use app::services::sandbox::Sandbox;
use app::testing::{join, space_of};
use laravel::ai::{Agent, Reply};
use laravel::model::update;
use laravel::testing::prelude::*;
use serde_json::Value;

async fn settle(nano: &Nano) -> laravel::Result<()> {
    let runner = laravel::resolve::<Runner>().await?;

    for _ in 0..6000 {
        if !runner.is_active(nano.id) {
            return Ok(());
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("it never ended");
}

async fn nano(user: &User, name: &str) -> laravel::Result<Nano> {
    let mut nano = Nano::factory().of(user).create().await?;
    update!(nano { name: name }).await?;
    open_conversation(&nano).await?;

    Ok(nano)
}

fn command(command: &str) -> Reply {
    Reply::call("run_command", json!({ "command": command }))
}

async fn say(nano: &Nano, user: &User, message: &str) -> laravel::Result<()> {
    runs::enqueue(nano, user, Trigger::Message, message).await?;

    settle(nano).await
}

/// What the page has for someone, and what the sidebar counts.
async fn waiting(app: &Application, user: &User) -> (Vec<Value>, Value) {
    let page = app.get("/approvals").acting_as(user).await;
    let page = page.assert_ok().assert_inertia();
    let approvals = page.prop("approvals").and_then(Value::as_array);

    (
        approvals.cloned().expect("a list"),
        page.prop("toApprove").cloned().expect("a count"),
    )
}

/// The command each card asks about.
fn commands(approvals: &[Value]) -> Vec<&str> {
    approvals
        .iter()
        .filter_map(|approval| approval["card"]["questions"][0]["arguments"]["command"].as_str())
        .collect()
}

async fn answer(app: &Application, user: &User, approval: &Value, approve: bool) -> laravel::Result<()> {
    let card = &approval["card"];

    app.post(format!("/nanos/{}/approvals", approval["nano"]["id"]))
        .acting_as(user)
        .json(json!({
            "message_id": card["message_id"],
            "calls": [card["questions"][0]["id"]],
            "approve": approve,
        }))
        .await
        .assert_redirect();

    let nano = Nano::find_or_fail(approval["nano"]["id"].as_u64().expect("an ID")).await?;

    settle(&nano).await
}

#[laravel::test]
async fn everything_that_waits_is_answered_in_one_place(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let _model = NanoAgent::fake()
        .script([command("ls")])
        .script([command("rm notes")])
        .script([command("date")])
        .reply("Looked.")
        .reply("Kept them.")
        .prevent_stray_prompts();
    let user = User::factory().create().await?;
    let (ada, bo) = (nano(&user, "Ada").await?, nano(&user, "Bo").await?);
    let group = groups::start(space_of(&user), &user, "Launch", &[ada.id, bo.id])
        .await?
        .expect("a group");

    assert_eq!(waiting(&app, &user).await, (Vec::new(), json!(0)));

    say(&bo, &user, "What's there?").await?;
    say(&ada, &user, "Remove my notes").await?;
    groups::post(&group, &user, "@Ada what day is it?", &[ada.id])
        .await?
        .expect("sent");
    settle(&ada).await?;

    let (approvals, count) = waiting(&app, &user).await;
    assert_eq!(commands(&approvals), ["ls", "rm notes", "date"]);
    assert_eq!(count, json!(3));
    assert_eq!(approvals[0]["nano"]["name"], "Bo");
    assert_eq!(approvals[0]["group"], Value::Null);
    // They're only in one space...
    assert_eq!(approvals[0]["space"], Value::Null);
    assert_eq!(approvals[0]["nano"]["is_shared"], false);
    assert_eq!(approvals[2]["group"], json!({ "id": group.id, "name": "Launch" }));

    answer(&app, &user, &approvals[0], true).await?;
    answer(&app, &user, &approvals[1], false).await?;

    assert_eq!(sandbox.commands(), ["ls"]);
    let (approvals, count) = waiting(&app, &user).await;
    assert_eq!((commands(&approvals), count), (vec!["date"], json!(1)));

    Ok(())
}

#[laravel::test]
async fn everyone_only_finds_what_is_theirs_to_answer(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let _model = NanoAgent::fake()
        .script([command("cat anns-diary")])
        .script([command("cat bens-diary")])
        .script([command("cat home")])
        .prevent_stray_prompts();
    let (ann, ben) = (User::factory().create().await?, User::factory().create().await?);
    let shared = nano(&ann, "Ada").await?;
    let own = nano(&ben, "Bo").await?;
    join(&ben, shared.space_id).await?;

    say(&shared, &ann, "Read mine").await?;
    say(&shared, &ben, "Read mine").await?;
    say(&own, &ben, "Look around").await?;

    let (anns, count) = waiting(&app, &ann).await;
    assert_eq!((commands(&anns), count), (vec!["cat anns-diary"], json!(1)));
    assert_eq!(anns[0]["nano"]["is_shared"], true);

    // All of his spaces, and which one each is in...
    let (bens, count) = waiting(&app, &ben).await;
    assert_eq!((commands(&bens), count), (vec!["cat bens-diary", "cat home"], json!(2)));
    assert!(bens.iter().all(|approval| approval["space"].is_string()));

    // Nothing of a space he isn't in any more.
    let member = SpaceMember::query()
        .filter(SpaceMember::user_id.eq(ben.id) & SpaceMember::space_id.eq(shared.space_id))
        .first_or_fail()
        .await?;
    members::remove(&member, &ann).await?;
    let (bens, count) = waiting(&app, &ben).await;
    assert_eq!((commands(&bens), count), (vec!["cat home"], json!(1)));

    Ok(())
}
