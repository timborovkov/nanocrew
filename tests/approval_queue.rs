//! The page with everything that waits for someone's OK.

use std::sync::{Arc, Mutex};

use app::actions::nanos::open_conversation;
use app::actions::{approval_queue, groups, history, members, runs, waiting};
use app::ai::NanoAgent;
use app::models::{ChatId, Nano, Run, SpaceMember, Trigger, User};
use app::services::sandbox::Sandbox;
use app::testing::{join, settle, space_of};
use laravel::ai::{Agent, Reply};
use laravel::db;
use laravel::model::update;
use laravel::testing::prelude::*;
use serde_json::Value;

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
    assert_eq!(approvals[0]["place"], Value::Null);
    // They're only in one space...
    assert_eq!(approvals[0]["space"], Value::Null);
    assert_eq!(approvals[0]["nano"]["is_shared"], false);
    assert_eq!(
        approvals[2]["place"],
        json!({ "href": format!("/groups/{}", group.id), "name": "Launch" })
    );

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

/// What SQLite does for a query.
#[derive(Debug, db::FromRow)]
struct Step {
    detail: String,
}

/// A partial index only counts for a query with its conditions, word for word. Without it nothing fails, but each
/// page and each step reads all that a nano ever did.
#[laravel::test]
async fn what_is_asked_all_the_time_has_an_index(_app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = nano(&user, "Robin").await?;
    let _model = NanoAgent::fake().reply("Hi.").reply("Hi again.");
    say(&nano, &user, "Hello").await?;
    // Only a nano that also works by itself counts what was said...
    runs::enqueue(&nano, &user, Trigger::Routine, "Look around").await?;
    settle(&nano).await?;
    let run = Run::query().order_by(Run::id.desc()).first_or_fail().await?;

    let asked = Arc::new(Mutex::new(Vec::new()));
    let heard = asked.clone();
    db::listen(move |query| heard.lock().expect("no panic").push(query.sql.clone()));

    runs::latest(&nano, ChatId::Nano(nano.id)).await?;
    approval_queue::count(&user).await?;
    waiting::has_takeover(&nano).await?;
    history::before(&nano, &run).await?;

    let asked = asked.lock().expect("no panic").clone();
    let the_one_with = |part: &str| asked.iter().find(|sql| sql.contains(part)).expect(part).clone();
    let latest = the_one_with("order by `runs`.`updated_at` desc");

    for (sql, index) in [
        (latest.clone(), "latest_runs"),
        (the_one_with("waits_in IS NOT NULL AND user_id"), "waiting_runs"),
        (
            the_one_with("`runs`.`waits_in` is not null"),
            "runs_nano_id_status_id_index",
        ),
        (
            the_one_with("`runs`.`summary_until` is not null"),
            "runs_with_summaries",
        ),
        (
            the_one_with("SELECT COUNT(*) FROM agent_conversation_messages"),
            "agent_messages_said",
        ),
    ] {
        // No plan depends on what's asked for...
        let plan = format!("EXPLAIN QUERY PLAN {}", sql.replace('?', "1"));
        let steps: Vec<Step> = db::default_connection()?
            .query(db::AssertSqlSafe(plan))
            .select_as()
            .await?;

        assert!(
            steps.iter().any(|step| step.detail.contains(index)),
            "{index}: {steps:#?}"
        );
    }

    // What a nano does by itself is spelled out there, so a new kind has to get into the index too...
    let (_, left_out) = latest.split_once("trigger NOT IN (").expect("what it leaves out");
    let (left_out, _) = left_out.split_once(')').expect("its end");
    let mut left_out: Vec<_> = left_out.split(", ").map(str::to_owned).collect();
    let mut looks_back: Vec<_> = Trigger::LOOKS_BACK
        .iter()
        .map(|trigger| json!(trigger).to_string().replace('"', "'"))
        .collect();
    left_out.sort();
    looks_back.sort();

    assert_eq!(left_out, looks_back);

    Ok(())
}
