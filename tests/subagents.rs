//! What a nano's subagents share with it, and what stays apart.

use std::time::Duration;

use app::actions::nanos::open_conversation;
use app::actions::transcripts::Transcript;
use app::actions::{chats, crew, group_chats, groups, nano_choices, runs, steering, waiting};
use app::ai::NanoAgent;
use app::models::{ApprovalMode, ChatId, Group, GroupMessage, Nano, Run, RunStatus, Subagent, Trigger, User};
use app::services::runner::Runner;
use app::services::sandbox::Sandbox;
use app::testing::{join, owner, space_of};
use laravel::ai::{Agent, Reply};
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::Value;

async fn wait_until(what: &str, mut done: impl AsyncFnMut() -> laravel::Result<bool>) -> laravel::Result<()> {
    for _ in 0..3000 {
        if done().await? {
            return Ok(());
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("{what} never happened");
}

async fn settle(nano: &Nano) -> laravel::Result<()> {
    let runner = laravel::resolve::<Runner>().await?;

    wait_until("the end", async || Ok(!runner.is_active(nano.id))).await
}

async fn has(run: &Run, status: RunStatus) -> laravel::Result<()> {
    wait_until("that status", async || {
        Ok(Run::find_or_fail(run.id).await?.status == status)
    })
    .await
}

async fn nano() -> laravel::Result<(User, Nano)> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).trusted().create().await?;
    open_conversation(&nano).await?;

    Ok((user, nano))
}

async fn subagent(nano: &Nano, group_id: Option<u64>) -> laravel::Result<Subagent> {
    let conversation_id = laravel::str::uuid7().to_string();
    open_conversation(&Nano {
        conversation_id: conversation_id.clone(),
        ..nano.clone()
    })
    .await?;

    create!(Subagent {
        nano_id: nano.id,
        user_id: nano.creator_id,
        group_id: group_id,
        conversation_id: conversation_id,
        name: "Research",
    })
    .await
}

/// Work for a subagent, which isn't started yet.
async fn task(nano: &Nano, subagent: &Subagent, prompt: &str) -> laravel::Result<Run> {
    create!(Run {
        nano: nano,
        user_id: nano.creator_id,
        group_id: subagent.group_id,
        subagent_id: subagent.id,
        trigger: Trigger::Recovery,
        status: RunStatus::Queued,
        prompt: prompt,
        prompt_saved: false,
        attempts: 0_u32,
    })
    .await
}

async fn message(nano: &Nano, text: &str) -> laravel::Result<Run> {
    runs::enqueue(nano, owner(nano).await?, Trigger::Message, text).await
}

fn command(command: &str) -> Reply {
    Reply::call("run_command", json!({ "command": command }))
}

async fn chat(nano: &Nano) -> laravel::Result<Value> {
    Ok(serde_json::to_value(chats::load(nano, owner(nano).await?).await?)?)
}

async fn group_of(user: &User, nano: &Nano) -> laravel::Result<Group> {
    let other = Nano::factory().of(user).create().await?;
    open_conversation(&other).await?;

    groups::start(space_of(user), user, "Launch", &[nano.id, other.id])
        .await?
        .map_err(|refusal| laravel::abort_with(422, refusal))
}

#[laravel::test]
async fn each_works_in_a_conversation_of_its_own(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let group = group_of(&user, &nano).await?;
    app.swap(Sandbox::fake());

    for group_id in [None, Some(group.id)] {
        let subagent = subagent(&nano, group_id).await?;
        let run = task(&nano, &subagent, "Find the date").await?;
        let _fake = NanoAgent::fake().reply("It's in May.").prevent_stray_prompts();

        runs::start(&nano).await?;
        settle(&nano).await?;
        assert_eq!(Run::find_or_fail(run.id).await?.status, RunStatus::Completed);
        assert_eq!(run.conversation(), ChatId::Subagent(subagent.id));
        assert_eq!(run.chat(), ChatId::shared(nano.id, group_id));

        let here = groups::present(&nano, run.conversation()).await?.expect("a subagent");
        assert_eq!(here.conversation_id, subagent.conversation_id);
        assert_eq!(groups::chat_of(&here).await?, run.conversation());
        assert_eq!(Transcript::load(&here).await?.every_run(), [run.id]);
        assert!(Transcript::load(&nano).await?.every_run().is_empty());
    }

    // What it says in a group isn't the nano's answer there...
    assert_eq!(GroupMessage::query().count().await?, 0);

    // It's only that nano's...
    let other = Nano::factory().of(&user).create().await?;
    let subagent = subagent(&nano, None).await?;
    assert!(groups::present(&other, ChatId::Subagent(subagent.id)).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn the_nano_does_not_wait_for_its_subagents(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano().await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let (one, two) = (subagent(&nano, None).await?, subagent(&nano, None).await?);
    let fake = NanoAgent::fake()
        .script([command("one")])
        .script([command("two")])
        .prevent_stray_prompts();
    let first = task(&nano, &one, "One").await?;
    let second = task(&nano, &two, "Two").await?;
    let next = task(&nano, &one, "Then this").await?;

    runs::start(&nano).await?;
    wait_until("both commands", async || Ok(sandbox.commands().len() == 2)).await?;
    drop(fake);

    // Each does one thing after the other...
    assert_eq!(Run::find_or_fail(next.id).await?.status, RunStatus::Queued);

    let _fake = NanoAgent::fake().reply("Hi!").prevent_stray_prompts();
    let hello = message(&nano, "Hello").await?;
    has(&hello, RunStatus::Completed).await?;

    for run in [&first, &second] {
        assert_eq!(Run::find_or_fail(run.id).await?.status, RunStatus::Running);
    }

    let runner = laravel::resolve::<Runner>().await?;
    assert!(runner.is_active(nano.id) && runner.reserve(nano.id).is_none());

    for run in [&first, &second, &next] {
        runner.stop(nano.id, run.id);
    }

    settle(&nano).await
}

#[laravel::test]
async fn stopping_one_leaves_the_commands_of_the_others(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano().await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let (one, two) = (subagent(&nano, None).await?, subagent(&nano, None).await?);
    let _fake = NanoAgent::fake()
        .script([command("one")])
        .script([command("two")])
        .script([command("three")])
        .prevent_stray_prompts();
    let first = task(&nano, &one, "One").await?;
    let second = task(&nano, &two, "Two").await?;
    let runner = laravel::resolve::<Runner>().await?;

    let third = message(&nano, "Three").await?;
    wait_until("all commands", async || Ok(sandbox.commands().len() == 3)).await?;

    runner.stop(nano.id, first.id);
    has(&first, RunStatus::Stopped).await?;

    assert_eq!(sandbox.interrupted_runs(), [first.id]);
    assert!(!sandbox.was_interrupted());
    assert_eq!(Run::find_or_fail(second.id).await?.status, RunStatus::Running);

    // The nano's own work ends by itself too...
    runner.stop(nano.id, third.id);
    wait_until("the second stop", async || Ok(sandbox.interrupted_runs().len() == 2)).await?;
    assert!(!sandbox.was_interrupted());
    assert_eq!(Run::find_or_fail(second.id).await?.status, RunStatus::Running);

    // Nothing else is at work any more, so the whole computer stops...
    wait_until("the nano's own end", async || {
        Ok(runner.reserve_nano(nano.id).is_some())
    })
    .await?;
    runner.stop(nano.id, second.id);
    settle(&nano).await?;
    assert!(sandbox.was_interrupted());

    Ok(())
}

#[laravel::test]
async fn holding_a_nano_holds_its_subagents(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let runner = laravel::resolve::<Runner>().await?;
    let subagent = subagent(&nano, None).await?;
    let run = task(&nano, &subagent, "Look around").await?;
    let _fake = NanoAgent::fake().script([command("ls")]).prevent_stray_prompts();

    let held = runner.reserve(nano.id).expect("a free nano");
    runs::start(&nano).await?;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(Run::find_or_fail(run.id).await?.status, RunStatus::Queued);

    // Whoever held it only wakes the nano...
    drop(held);
    runner.wake(nano.id)?;
    wait_until("its command", async || Ok(sandbox.commands().len() == 1)).await?;

    // The nano itself does nothing, and still it can't be deleted...
    app.delete(format!("/nanos/{}", nano.id))
        .acting_as(&user)
        .await
        .assert_status(409);

    // Someone who only needs the nano's own hands gets them, and nothing starts there meanwhile...
    let mut held = runner.reserve_nano(nano.id).expect("the nano itself is free");
    assert!(runner.is_held(nano.id));
    assert!(!held.take_all());
    drop(held);
    assert!(!runner.is_held(nano.id));

    runner.stop(nano.id, run.id);
    settle(&nano).await?;

    let mut held = runner.reserve_nano(nano.id).expect("a free nano");
    assert!(held.take_all());
    task(&nano, &subagent, "Once more").await?;
    runs::start(&nano).await?;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(sandbox.commands().len(), 1);
    drop(held);

    Ok(())
}

#[laravel::test]
async fn a_restart_goes_on_with_each(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano().await?;
    app.swap(Sandbox::fake());
    let (one, two) = (subagent(&nano, None).await?, subagent(&nano, None).await?);
    let (first, second) = (task(&nano, &one, "One").await?, task(&nano, &two, "Two").await?);
    let mut given_up = task(&nano, &two, "Three").await?;

    db::table("runs")
        .update(db::values! { status: "running", attempts: 1 })
        .await?;
    update!(given_up { attempts: 3_u32 }).await?;

    let _fake = NanoAgent::fake()
        .reply("Done.")
        .reply("Done too.")
        .prevent_stray_prompts();
    app.tick("recover-runs").await?;
    settle(&nano).await?;

    for run in [&first, &second] {
        let run = Run::find_or_fail(run.id).await?;
        assert_eq!((run.status, run.attempts), (RunStatus::Completed, 2));
    }
    assert_eq!(Run::find_or_fail(given_up.id).await?.status, RunStatus::Failed);

    Ok(())
}

#[laravel::test]
async fn picking_up_one_leaves_the_commands_of_the_others(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano().await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let (one, two) = (subagent(&nano, None).await?, subagent(&nano, None).await?);
    let fake = NanoAgent::fake().script([command("one")]).prevent_stray_prompts();
    let first = task(&nano, &one, "One").await?;
    runs::start(&nano).await?;
    wait_until("its command", async || Ok(sandbox.commands().len() == 1)).await?;
    drop(fake);

    // Nobody is on this one, such as after an error...
    let mut second = task(&nano, &two, "Two").await?;
    update!(second {
        status: RunStatus::Running
    })
    .await?;
    let _fake = NanoAgent::fake().reply("Done.").prevent_stray_prompts();
    app.tick("recover-runs").await?;
    has(&second, RunStatus::Completed).await?;

    assert_eq!(sandbox.interrupted_runs(), [second.id]);
    assert!(!sandbox.was_interrupted());
    assert_eq!(Run::find_or_fail(first.id).await?.status, RunStatus::Running);

    laravel::resolve::<Runner>().await?.stop(nano.id, first.id);
    settle(&nano).await
}

#[laravel::test]
async fn its_runs_are_not_the_chats(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let group = group_of(&user, &nano).await?;
    let (own, grouped) = (subagent(&nano, None).await?, subagent(&nano, Some(group.id)).await?);
    let _fake = NanoAgent::fake()
        .script([command("one")])
        .script([command("two")])
        .prevent_stray_prompts();
    let own = task(&nano, &own, "One").await?;
    let grouped = task(&nano, &grouped, "Two").await?;
    runs::start(&nano).await?;
    wait_until("both commands", async || Ok(sandbox.commands().len() == 2)).await?;

    let before = chat(&nano).await?;
    assert_eq!(before["entries"].as_array().map(Vec::len), Some(0));
    assert_eq!(before["queued"].as_array().map(Vec::len), Some(0));
    assert!(!before["draft"].to_string().contains("run_command"));
    assert_eq!(before["working"], false);

    let person = owner(&nano).await?;
    let here = serde_json::to_value(group_chats::load(&group, person).await?)?;
    assert_eq!(here["members"][0]["working"], false, "{here}");
    let sidebar = serde_json::to_value(crew::load(nano.space_id, person).await?)?;
    assert_eq!(sidebar[0]["status"], "ready");
    let sidebar = serde_json::to_value(groups::list(nano.space_id, person).await?)?;
    assert_eq!(
        (&sidebar[0]["status"], &sidebar[0]["working"]),
        (&json!("ready"), &json!(false))
    );

    // A message doesn't join them, and they aren't the latest work here...
    assert!(!steering::allowed(&nano).await?);
    assert!(runs::latest(&nano, ChatId::Nano(nano.id)).await?.is_none());
    assert!(runs::latest(&nano, ChatId::Group(group.id)).await?.is_none());
    for run in [&own, &grouped] {
        let latest = runs::latest(&nano, run.conversation()).await?;
        assert_eq!(latest.map(|run| run.id), Some(run.id));
    }

    let runner = laravel::resolve::<Runner>().await?;
    runner.stop(nano.id, own.id);
    runner.stop(nano.id, grouped.id);
    settle(&nano).await
}

#[laravel::test]
async fn what_it_saw_from_outside_is_not_in_the_chat(_app: Application) -> laravel::Result<()> {
    let (_, nano) = nano().await?;
    let (one, two) = (subagent(&nano, None).await?, subagent(&nano, None).await?);
    let mut run = task(&nano, &one, "Read that page").await?;
    update!(run {
        status: RunStatus::Completed,
        prompt_saved: true,
        outside: true,
    })
    .await?;

    let sees = async |chat: ChatId| -> laravel::Result<bool> {
        let here = groups::present(&nano, chat).await?.expect("a conversation");

        app::actions::approvals::has_outside_content(&here).await
    };

    assert!(sees(ChatId::Subagent(one.id)).await?);
    assert!(!sees(ChatId::Subagent(two.id)).await?);
    assert!(!sees(ChatId::Nano(nano.id)).await?);

    // The other way around too...
    update!(run { subagent_id: None }).await?;
    assert!(!sees(ChatId::Subagent(one.id)).await?);
    assert!(sees(ChatId::Nano(nano.id)).await?);

    Ok(())
}

#[laravel::test]
async fn a_question_in_its_conversation_is_not_the_chats(_app: Application) -> laravel::Result<()> {
    let (_, nano) = nano().await?;
    let subagent = subagent(&nano, None).await?;
    let mut run = task(&nano, &subagent, "Two").await?;
    update!(run {
        status: RunStatus::Waiting,
        prompt_saved: true,
        waits_in: Some(7_u64),
    })
    .await?;

    assert!(!runs::asks_for_owner(&run));
    assert_eq!(waiting::latest(&nano).await?, 0);
    let here = groups::present(&nano, run.conversation()).await?.expect("a subagent");
    assert_eq!(waiting::latest(&here).await?, 7);

    Ok(())
}

#[laravel::test]
async fn a_message_it_never_read_is_not_held_for_the_chat(_app: Application) -> laravel::Result<()> {
    let (_, nano) = nano().await?;
    let subagent = subagent(&nano, None).await?;
    let mut run = task(&nano, &subagent, "Go on").await?;
    update!(run {
        trigger: Trigger::Message,
        status: RunStatus::Stopped,
    })
    .await?;

    assert!(runs::held(&nano).await?.is_empty());
    update!(run { subagent_id: None }).await?;
    assert_eq!(runs::held(&nano).await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn its_commands_count_as_the_nanos_for_a_page_that_waits(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano().await?;
    app.swap(Sandbox::fake());
    let person = owner(&nano).await?;
    nano_choices::set_mode(&nano, person, Some(ApprovalMode::Ask)).await?;
    let fake = NanoAgent::fake().script([command("ls")]).prevent_stray_prompts();
    let asks = message(&nano, "What's there?").await?;
    settle(&nano).await?;
    drop(fake);
    let mut asks = Run::find_or_fail(asks.id).await?;
    assert_eq!(asks.status, RunStatus::Waiting);

    nano_choices::set_mode(&nano, person, Some(ApprovalMode::Never)).await?;
    let subagent = subagent(&nano, None).await?;
    let _fake = NanoAgent::fake()
        .script([command("move the browser"), Reply::text("Done.")])
        .prevent_stray_prompts();
    task(&nano, &subagent, "Look around").await?;
    runs::start(&nano).await?;
    settle(&nano).await?;

    update!(asks { approved: Some(true) }).await?;
    let moved = waiting::make_way(&nano, &asks).await?;
    assert!(matches!(moved, waiting::Moved::IfCommandsCan));

    Ok(())
}

#[laravel::test]
async fn stop_in_a_chat_ends_the_subagents_that_work_there_for_you(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let group = group_of(&user, &nano).await?;
    let other = User::factory().create().await?;
    join(&other, nano.space_id).await?;
    nano_choices::set_mode(&nano, &other, Some(ApprovalMode::Never)).await?;
    let _fake = NanoAgent::fake()
        .script([command("one")])
        .script([command("two")])
        .script([command("three")])
        .script([command("four")])
        .prevent_stray_prompts();
    let mut work = Vec::new();

    for (group_id, user_id) in [
        (None, user.id),
        (None, other.id),
        (Some(group.id), user.id),
        (Some(group.id), other.id),
    ] {
        let mut subagent = subagent(&nano, group_id).await?;
        update!(subagent { user_id: user_id }).await?;
        let mut run = task(&nano, &subagent, "Look around").await?;
        update!(run {
            user_id: user_id,
            chain: format!("{group_id:?} {user_id}")
        })
        .await?;
        work.push(run);
    }

    runs::start(&nano).await?;
    wait_until("all commands", async || Ok(sandbox.commands().len() == 4)).await?;
    let statuses = async || -> laravel::Result<Vec<RunStatus>> {
        let mut statuses = Vec::new();
        for run in &work {
            statuses.push(Run::find_or_fail(run.id).await?.status);
        }
        Ok(statuses)
    };
    let (stopped, running) = (RunStatus::Stopped, RunStatus::Running);

    runs::stop(&nano, &user).await?;
    has(&work[0], stopped).await?;
    assert_eq!(statuses().await?, [stopped, running, running, running]);

    runs::stop_group(&group, &user).await?;
    has(&work[2], stopped).await?;
    assert_eq!(statuses().await?, [stopped, running, stopped, running]);

    let runner = laravel::resolve::<Runner>().await?;
    runner.stop(nano.id, work[1].id);
    runner.stop(nano.id, work[3].id);
    settle(&nano).await
}

#[laravel::test]
async fn the_whole_computer_stops_if_one_runs_commands_cannot_be_ended(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano().await?;
    let sandbox = app.swap(Sandbox::fake_that_never_finishes());
    let subagent = subagent(&nano, None).await?;
    let _fake = NanoAgent::fake()
        .script([command("one")])
        .script([command("two")])
        .prevent_stray_prompts();
    let run = task(&nano, &subagent, "Look around").await?;
    let own = message(&nano, "Go").await?;
    wait_until("both commands", async || Ok(sandbox.commands().len() == 2)).await?;

    sandbox.cling_to_runs();
    let runner = laravel::resolve::<Runner>().await?;
    runner.stop(nano.id, run.id);
    has(&run, RunStatus::Stopped).await?;
    assert!(sandbox.was_interrupted());

    runner.stop(nano.id, own.id);
    settle(&nano).await
}

#[laravel::test]
async fn a_command_under_way_counts_for_a_page_that_waits(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano().await?;
    app.swap(Sandbox::fake());
    let person = owner(&nano).await?;
    nano_choices::set_mode(&nano, person, Some(ApprovalMode::Ask)).await?;
    let _fake = NanoAgent::fake().script([command("ls")]).prevent_stray_prompts();
    let asks = message(&nano, "What's there?").await?;
    settle(&nano).await?;
    let mut asks = Run::find_or_fail(asks.id).await?;
    update!(asks { approved: Some(true) }).await?;

    let subagent = subagent(&nano, None).await?;
    let mut run = task(&nano, &subagent, "Look around").await?;
    assert_eq!(waiting::make_way(&nano, &asks).await?, waiting::Moved::No);

    // Its command may have begun long before the question...
    update!(run {
        status: RunStatus::Running
    })
    .await?;
    assert_eq!(waiting::make_way(&nano, &asks).await?, waiting::Moved::IfCommandsCan);

    Ok(())
}
