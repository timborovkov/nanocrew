use app::actions::approvals::Gate;
use app::actions::github_access::{self, Repositories};
use app::actions::nanos::open_conversation;
use app::actions::{chats, coding, coding_sessions, coding_steps, groups, history, runs, spending};
use app::ai::{Abilities, NanoAgent};
use app::models::{
    ApprovalMode, ChatId, CodingAgent, CodingComputer, CodingSession, CodingStep, CodingWorkplace, Errand, McpServer,
    Nano, Outcome, Room, Run, RunStatus, SignIn, Trigger, User,
};
use app::services::runner::Runner;
use app::services::sandbox::{Browser, Halt, Sandbox};
use app::testing::{join, settle};
use laravel::ai::{Agent, AgentFake, Reply};
use laravel::db::Json;
use laravel::http::client::{self, Request};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::Value;

/// Someone whose Claude Code is signed in, with a nano that may use it in one workplace.
async fn set_up(sandbox: &Sandbox, asks: bool) -> laravel::Result<(User, Nano)> {
    // GitHub is asked for a pull request after each turn, and `tests/pull_requests.rs` is about that...
    std::mem::forget(client::fake().with("https://api.github.com/*", 404));
    let mut user = User::factory().create().await?;
    update!(user {
        approval_mode: ApprovalMode::Ask
    })
    .await?;
    let nano = Nano::factory().of(&user).create().await?;
    open_conversation(&nano).await?;
    let computer = coding::computer_for(&user, &app::testing::login()).await?;
    sandbox.start(&computer.sandbox).await?;
    CodingComputer::query()
        .filter(CodingComputer::id.eq(computer.id))
        .update()
        .agents(Json(vec![CodingAgent::Claude, CodingAgent::Codex]))
        .await?;
    workplace(&user, "Shop", asks).await?;

    Ok((user, nano))
}

fn with_a_server_key() -> Application {
    app::testing::configure()
        .with_env("ANTHROPIC_API_KEY", "sk-ant-from-the-server")
        .create()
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

async fn workplace(user: &User, name: &str, asks: bool) -> laravel::Result<CodingWorkplace> {
    create!(CodingWorkplace {
        user_id: user.id,
        name: name,
        repository: "mara/shop",
        branch: Some("next".to_owned()),
        note: "The web shop",
        all_nanos: true,
        asks: asks,
    })
    .await
}

async fn say(nano: &Nano, user: &User, message: &str) -> laravel::Result<Run> {
    let run = runs::enqueue(nano, user, Trigger::Message, message).await?;
    settle(nano).await?;

    Ok(run)
}

async fn over(sandbox: &Sandbox, nano: &Nano, said: &str) -> laravel::Result<()> {
    let session = session().await?;
    sandbox.answer_commands(&format!("{} {said}", session.session));
    sandbox.go_on(false);
    coding_sessions::follow().await?;

    settle(nano).await
}

async fn session() -> laravel::Result<CodingSession> {
    CodingSession::query()
        .order_by(CodingSession::id.desc())
        .first_or_fail()
        .await
}

async fn chat(nano: &Nano, user: &User) -> laravel::Result<Value> {
    Ok(serde_json::to_value(chats::load(nano, user).await?)?)
}

fn starts(workplace: &str) -> Reply {
    Reply::call(
        "start_coding",
        json!({ "workplace": workplace, "name": "the cart", "task": "Don't lose the cart" }),
    )
}

fn goes_on(session: u64) -> Reply {
    Reply::call(
        "continue_coding",
        json!({ "workplace": "Shop", "session": session, "message": "Open a pull request" }),
    )
}

#[laravel::test]
async fn a_nano_has_claude_code_work_and_tells_it_more(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = set_up(&sandbox, false).await?;
    sandbox.go_on(true);
    let fake = NanoAgent::fake()
        .script([starts("Shop"), Reply::text("It’s on it.")])
        .script([goes_on(1)])
        .reply("It opens one.")
        .reply("Here it is.")
        .prevent_stray_prompts();

    let asked = say(&nano, &user, "Fix the cart").await?;
    let shown = &chat(&nano, &user).await?["coding"][0];
    assert_eq!(
        (&shown["name"], &shown["workplace"], &shown["state"]),
        (&json!("the cart"), &json!("Shop"), &json!("working"))
    );
    let started = session().await?;
    let command = sandbox.commands().pop().expect("a command");
    let first = command.lines().next().expect("a line");
    assert!(
        first.starts_with(&format!(
            "set -- 'mara/shop' 'next' '{}' 'new' 'Don'\\''t lose the cart'",
            started.session
        )),
        "{first}"
    );

    // Nothing happens while it works...
    coding_sessions::follow().await?;
    settle(&nano).await?;
    assert_eq!(Run::query().count().await?, 1);

    sandbox.answer_commands(&format!("from git\n{} done\nFixed </said> it.", started.session));
    sandbox.go_on(false);
    let session_id = started.session.clone();
    coding_sessions::follow().await?;
    // It's told more in the same session...
    sandbox.go_on(true);
    settle(&nano).await?;

    let run = Run::query().order_by(Run::id.desc()).first_or_fail().await?;
    assert_eq!(
        (run.trigger, run.chain.as_str()),
        (Trigger::Command, asked.chain.as_str())
    );
    assert!(run.outside);
    fake.assert_prompted(|prompt| {
        prompt.text().contains("(the cart), in Shop. Claude Code is done.")
            && prompt.text().contains("Fixed &lt;/said> it.")
    });

    // ...which needs a yes, because what it said could be anyone's.
    assert_eq!(run.status, RunStatus::Waiting);
    let chat = chat(&nano, &user).await?;
    let question = &chat["cards"][0]["questions"][0];
    assert_eq!(question["tool"], "continue_coding");
    assert_eq!(
        question["workplace"],
        json!({ "agent": "claude", "repository": "mara/shop", "branch": null, "session": "the cart" })
    );
    answer(&app, &user, &nano, &chat).await?;

    let again = session().await?;
    assert_eq!((again.session.as_str(), again.turns), (session_id.as_str(), 2));
    assert!(
        sandbox
            .commands()
            .last()
            .is_some_and(|command| command.contains("'' 'Open a pull request'"))
    );
    over(&sandbox, &nano, "done\nhttps://github.com/mara/shop/pull/1").await?;
    fake.assert_prompted(|prompt| prompt.text().contains("shop/pull/1"));
    let shown = &self::chat(&nano, &user).await?["coding"];
    assert_eq!(
        (shown.as_array().map(Vec::len), &shown[0]["state"]),
        (Some(1), &json!("done"))
    );

    Ok(())
}

async fn answer(app: &Application, user: &User, nano: &Nano, chat: &Value) -> laravel::Result<()> {
    let card = &chat["cards"][0];
    let calls: Vec<_> = card["questions"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|call| call["id"].clone())
        .collect();
    app.post(format!("/nanos/{}/approvals", nano.id))
        .acting_as(user)
        .json(json!({ "message_id": card["message_id"], "calls": calls, "approve": true, "always": false }))
        .await
        .assert_redirect();

    settle(nano).await
}

#[laravel::test]
async fn its_owner_says_yes_first_and_can_stop_it(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = set_up(&sandbox, true).await?;
    sandbox.go_on(true);
    let _fake = NanoAgent::fake()
        .script([starts("Shop"), Reply::text("It’s on it.")])
        .prevent_stray_prompts();

    say(&nano, &user, "Fix the cart").await?;
    assert_eq!(CodingSession::query().count().await?, 0);
    let asked = chat(&nano, &user).await?;
    assert_eq!(asked["cards"][0]["offer"], Value::Null);
    answer(&app, &user, &nano, &asked).await?;
    assert!(session().await?.command.is_some());

    app.post(format!("/nanos/{}/stop", nano.id)).acting_as(&user).await;
    assert_eq!(session().await?.command, None);
    assert_eq!(sandbox.interrupted_runs(), [(session().await?.mark, Halt::ForGood)]);
    coding_sessions::follow().await?;
    settle(&nano).await?;
    assert_eq!(chat(&nano, &user).await?["coding"][0]["state"], "stopped");

    Ok(())
}

#[laravel::test]
async fn a_nano_only_gets_the_workplaces_it_may_use(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = set_up(&sandbox, false).await?;
    sandbox.go_on(true);
    workplace(&User::factory().create().await?, "Theirs", false).await?;
    CodingWorkplace::query()
        .filter(CodingWorkplace::user_id.eq(user.id))
        .update()
        .all_nanos(false)
        .await?;
    let _fake = NanoAgent::fake()
        .script([starts("Shop")])
        .reply("I have none.")
        .script([starts("Theirs")])
        .script([starts("Shop"), Reply::text("It’s on it.")])
        .prevent_stray_prompts();

    say(&nano, &user, "Hi").await?;
    assert_eq!(CodingSession::query().count().await?, 0);

    let workplace = CodingWorkplace::query()
        .filter(CodingWorkplace::user_id.eq(user.id))
        .first_or_fail()
        .await?;
    workplace.nanos().sync(&[nano.id]).await?;
    say(&nano, &user, "Fix the cart").await?;

    // Someone else's was refused...
    assert_eq!(CodingSession::query().count().await?, 1);
    assert_eq!(session().await?.workplace, "Shop");

    Ok(())
}

/// A run in which this nano sends agents off for this person, after a message of theirs.
async fn at_work(nano: &Nano, user: &User) -> laravel::Result<Run> {
    create!(Run {
        room: Room::MAIN,
        nano_id: nano.id,
        user_id: user.id,
        trigger: Trigger::Message,
        prompt: "Fix it",
        prompt_saved: true,
        attempts: 1_u32,
        chain: "one",
        status: RunStatus::Completed,
        ..
    })
    .await
}

async fn begin(nano: &Nano, run: &Run, what: &str) -> laravel::Result<CodingSession> {
    let place = CodingWorkplace::query()
        .filter(CodingWorkplace::user_id.eq(run.user_id))
        .first_or_fail()
        .await?;
    let task = coding_sessions::Task { what, task: what };

    coding_sessions::start(nano, Some(run.id), "call-1", &place, &task).await
}

async fn all_over() -> laravel::Result<()> {
    CodingSession::query()
        .update()
        .command(None::<String>)
        .waiting(None::<Json<Errand>>)
        .await?;

    Ok(())
}

/// This agent is done, and the others go on.
async fn ends(id: u64) -> laravel::Result<()> {
    CodingSession::query()
        .filter(CodingSession::id.eq(id))
        .update()
        .ended(Some(Outcome::Done))
        .outcome(Some("Claude Code is done.".to_owned()))
        .await?;

    Ok(())
}

/// Which tasks were given to an agent on the computer, in this order.
fn sent(sandbox: &Sandbox) -> Vec<String> {
    sandbox
        .commands()
        .iter()
        .filter_map(|command| {
            let arguments = command.lines().next()?.strip_prefix("set -- 'mara/shop' ")?;

            arguments.split('\'').nth(7).map(str::to_owned)
        })
        .collect()
}

async fn states(nano: &Nano, user: &User) -> laravel::Result<Vec<Value>> {
    let chat = chat(nano, user).await?;
    let lines = chat["coding"].as_array().into_iter().flatten();

    Ok(lines.map(|line| line["state"].clone()).collect())
}

#[laravel::test]
async fn a_nano_does_not_go_on_with_one_task_without_end(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = set_up(&sandbox, false).await?;
    let run = at_work(&nano, &user).await?;
    let place = CodingWorkplace::query().first_or_fail().await?;
    sandbox.go_on(true);
    let more = async |run: &Run, id| {
        let told = coding_sessions::go_on(&nano, Some(run.id), "call-2", &place, id, "More").await;
        all_over().await?;

        Ok::<_, laravel::Error>(told)
    };
    begin(&nano, &run, "the cart").await?;
    all_over().await?;

    for _ in 0..4 {
        more(&run, 1).await??;
    }

    let refused = more(&run, 1).await?;
    assert!(refused.is_err_and(|error| error.to_string().contains("5 times")));

    // Another task still goes, and so does this one once its owner wrote again...
    begin(&nano, &run, "the login").await?;
    all_over().await?;
    let later = at_work(&nano, &user).await?;
    more(&later, 1).await??;

    let unknown = more(&later, 99).await?;
    assert!(unknown.is_err_and(|error| error.to_string().contains("2 (the login), 1 (the cart)")));

    Ok(())
}

#[laravel::test]
async fn a_nano_does_not_start_new_tasks_without_end(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = set_up(&sandbox, false).await?;
    let run = at_work(&nano, &user).await?;
    sandbox.go_on(true);

    // Those that only wait count too...
    for _ in 0..30 {
        begin(&nano, &run, "the cart").await?;
    }

    let refused = begin(&nano, &run, "the cart").await;
    assert!(refused.is_err_and(|error| error.to_string().contains("30 tasks")));
    assert_eq!(sent(&sandbox).len(), 3);

    // After a new message, going on with an old one is a task like any other.
    all_over().await?;
    let run = at_work(&nano, &user).await?;
    let place = CodingWorkplace::query().first_or_fail().await?;

    for id in 1..=30 {
        coding_sessions::go_on(&nano, Some(run.id), "call-2", &place, id, "More").await?;
    }

    assert!(begin(&nano, &run, "the cart").await.is_err());

    Ok(())
}

#[laravel::test]
async fn what_there_is_no_room_for_waits_in_line(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = set_up(&sandbox, false).await?;
    let _fake = NanoAgent::fake()
        .reply("One is done.")
        .reply("And another.")
        .prevent_stray_prompts();
    let run = at_work(&nano, &user).await?;
    sandbox.go_on(true);

    for what in ["one", "two", "three", "four", "five"] {
        begin(&nano, &run, what).await?;
    }

    // Nothing starts while there's no room, however often anyone looks...
    coding_sessions::follow().await?;
    coding_steps::follow().await?;
    assert_eq!(sent(&sandbox), ["one", "two", "three"]);
    assert_eq!(
        states(&nano, &user).await?,
        ["working", "working", "working", "in_line", "in_line"]
    );
    let line = chat(&nano, &user).await?["coding"][3].clone();
    assert_eq!((&line["now"], &line["worked_ms"]), (&Value::Null, &json!(0)));
    let place = CodingWorkplace::query().first_or_fail().await?;
    let more = coding_sessions::go_on(&nano, Some(run.id), "call-2", &place, 4, "More").await;
    assert!(more.is_err_and(|error| error.to_string().contains("waits in line")));

    // Whoever came first is next, as its owner said yes to it, and all of that is in the database only. Two looks
    // at once don't start two...
    CodingWorkplace::query().update().branch("other").await?;
    ends(2).await?;
    let (first, second) = tokio::join!(coding_sessions::follow(), coding_sessions::follow());
    first?;
    second?;
    settle(&nano).await?;
    assert_eq!(sent(&sandbox), ["one", "two", "three", "four"]);
    assert!(
        sandbox
            .commands()
            .iter()
            .any(|command| { command.starts_with("set -- 'mara/shop' 'next' ") && command.contains("'new' 'four'") })
    );
    ends(1).await?;
    coding_sessions::follow().await?;
    settle(&nano).await?;
    assert_eq!(sent(&sandbox), ["one", "two", "three", "four", "five"]);
    assert_eq!(
        CodingSession::query()
            .filter(CodingSession::waiting.is_not_null())
            .count()
            .await?,
        0
    );

    Ok(())
}

fn with_room_for_one() -> Application {
    app::testing::configure()
        .with_env("CODING_AGENTS_AT_ONCE", "1")
        .create()
}

#[laravel::test(app = with_room_for_one)]
async fn everyone_has_a_line_of_their_own(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = set_up(&sandbox, false).await?;
    let (other, their_nano) = set_up(&sandbox, false).await?;
    join(&other, nano.space_id).await?;
    let run = at_work(&nano, &user).await?;
    sandbox.go_on(true);
    begin(&nano, &run, "one").await?;
    begin(&nano, &run, "two").await?;
    begin(&their_nano, &at_work(&their_nano, &other).await?, "theirs").await?;
    assert_eq!(sent(&sandbox), ["one", "theirs"]);

    // Nobody else sees what waits, can stop it, or ends it with their own Stop...
    assert_eq!(states(&nano, &user).await?, ["working", "in_line"]);
    assert_eq!(states(&nano, &other).await?, Vec::<Value>::new());
    app.post("/coding-sessions/2/stop")
        .acting_as(&other)
        .await
        .assert_forbidden();
    runs::stop(&nano, Room::MAIN, &other).await?;
    assert_eq!(states(&nano, &user).await?, ["working", "in_line"]);

    Ok(())
}

#[laravel::test(app = with_room_for_one)]
async fn what_waits_in_line_can_be_stopped(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = set_up(&sandbox, false).await?;
    let _fake = NanoAgent::fake().reply("Done.").prevent_stray_prompts();
    let run = at_work(&nano, &user).await?;
    sandbox.go_on(true);

    for what in ["one", "two", "three"] {
        begin(&nano, &run, what).await?;
    }

    // Only that one, and there's nothing on the computer to end...
    app.post("/coding-sessions/2/stop")
        .acting_as(&user)
        .await
        .assert_redirect();
    assert_eq!(states(&nano, &user).await?, ["working", "in_line"]);
    assert_eq!(sandbox.interrupted_runs(), []);
    assert_eq!(opened(&app, &user, &nano, 2).await?["state"], "stopped");
    ends(1).await?;
    coding_sessions::follow().await?;
    settle(&nano).await?;
    assert_eq!(sent(&sandbox), ["one", "three"]);

    // The agent never got that task, so nobody can go on with it...
    let place = CodingWorkplace::query().first_or_fail().await?;
    let more = coding_sessions::go_on(&nano, Some(run.id), "call-2", &place, 2, "More").await;
    assert!(more.is_err_and(|error| error.to_string().contains("knows nothing of the task")));

    // And Stop in the chat, a pause or the end of its nano ends all of them.
    for way in ["stop", "pause", "delete"] {
        begin(&nano, &run, "more").await?;
        let before = sent(&sandbox).len();

        match way {
            "stop" => runs::stop(&nano, Room::MAIN, &user).await?,
            "pause" => spending::pause(&user).await?,
            _ => nano.clone().delete().await?,
        }

        coding_sessions::follow().await?;
        coding_sessions::follow().await?;
        assert_eq!(coding_sessions::working().count().await?, 0, "{way}");
        assert_eq!(sent(&sandbox).len(), before, "{way}");
        User::query()
            .update()
            .nanos_paused_at(None::<laravel::time::Timestamp>)
            .await?;
        if way != "delete" {
            begin(&nano, &run, "again").await?;
        }
    }

    Ok(())
}

#[laravel::test(app = with_room_for_one)]
async fn what_was_cut_off_at_its_turn_does_not_start_twice(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = set_up(&sandbox, false).await?;
    let fake = NanoAgent::fake().reply("It was cut off.").prevent_stray_prompts();
    let run = at_work(&nano, &user).await?;
    sandbox.go_on(true);
    begin(&nano, &run, "one").await?;
    begin(&nano, &run, "two").await?;
    CodingSession::query()
        .filter(CodingSession::id.eq(1))
        .update()
        .command(None::<String>)
        .await?;

    // The server went away right after it was this one's turn...
    CodingSession::query()
        .filter(CodingSession::id.eq(2))
        .update()
        .waiting(None::<Json<Errand>>)
        .await?;
    coding_sessions::follow().await?;
    settle(&nano).await?;
    coding_sessions::follow().await?;

    assert_eq!(sent(&sandbox), ["one"]);
    fake.assert_prompted(|prompt| prompt.text().contains("cut off as it began"));
    assert_eq!(session().await?.command, None);

    Ok(())
}

#[laravel::test(app = with_room_for_one)]
async fn what_changed_while_something_waited_keeps_it_from_starting(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = set_up(&sandbox, false).await?;
    let fake = NanoAgent::fake()
        .reply("It changed.")
        .reply("You have to sign in.")
        .prevent_stray_prompts();
    let run = at_work(&nano, &user).await?;
    sandbox.go_on(true);

    for (signs_out, said) in [
        (false, "changed or deleted the code workplace"),
        (true, "isn't signed in"),
    ] {
        begin(&nano, &run, "one").await?;
        begin(&nano, &run, "two").await?;
        let before = sent(&sandbox).len();

        if signs_out {
            CodingComputer::query()
                .update()
                .agents(Json(vec![CodingAgent::Codex]))
                .await?;
        } else {
            CodingWorkplace::query().update().repository("mara/blog").await?;
        }

        CodingSession::query()
            .filter(CodingSession::waiting.is_null())
            .update()
            .command(None::<String>)
            .await?;
        coding_sessions::follow().await?;
        settle(&nano).await?;
        assert_eq!(sent(&sandbox).len(), before);
        fake.assert_prompted(|prompt| prompt.text().contains(said));
        let opened = opened(&app, &user, &nano, session().await?.id).await?;
        assert_eq!((&opened["state"], &opened["worked_ms"]), (&json!("failed"), &json!(0)));
        assert!(opened["error"].is_string());
        CodingWorkplace::query().update().repository("mara/shop").await?;
    }

    Ok(())
}

#[laravel::test]
async fn what_goes_wrong_is_said_in_our_words(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = set_up(&sandbox, false).await?;
    let fake = NanoAgent::fake()
        .script([starts("Shop"), Reply::text("It’s on it.")])
        .reply("You have to sign in.")
        .script([starts("Shop"), Reply::text("Still no.")])
        .prevent_stray_prompts();

    sandbox.go_on(true);
    say(&nano, &user, "Fix the cart").await?;
    over(&sandbox, &nano, "signed_out").await?;
    fake.assert_prompted(|prompt| prompt.text().contains("Claude Code isn't signed in"));
    app.get("/settings/coding")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("signed_in", json!(["codex"]));

    // Nothing is started then...
    let before = sandbox.commands().len();
    say(&nano, &user, "Try again").await?;
    assert_eq!(sandbox.commands().len(), before);
    assert_eq!(CodingSession::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn work_ends_with_its_nano_or_a_pause(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());

    for pauses in [true, false] {
        let (user, nano) = set_up(&sandbox, false).await?;
        sandbox.go_on(true);
        let _fake = NanoAgent::fake()
            .script([starts("Shop"), Reply::text("It’s on it.")])
            .prevent_stray_prompts();
        say(&nano, &user, "Fix the cart").await?;

        if pauses {
            spending::pause(&user).await?;
        } else {
            nano.delete().await?;
        }

        coding_sessions::follow().await?;
        assert_eq!(session().await?.command, None);
        assert_eq!(Run::query().filter(Run::trigger.eq(Trigger::Command)).count().await?, 0);
        assert!(!sandbox.interrupted_runs().is_empty());
        sandbox.go_on(false);
    }

    Ok(())
}

#[laravel::test]
async fn a_yes_is_for_the_repository_on_the_card(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = set_up(&sandbox, true).await?;
    sandbox.go_on(true);
    let _fake = NanoAgent::fake()
        .script([starts("Shop")])
        .reply("It changed.")
        .prevent_stray_prompts();
    say(&nano, &user, "Fix the cart").await?;
    let asked = chat(&nano, &user).await?;
    assert_eq!(
        asked["cards"][0]["questions"][0]["workplace"],
        json!({ "agent": "claude", "repository": "mara/shop", "branch": "next", "session": null })
    );

    CodingWorkplace::query().update().repository("mara/blog").await?;
    assert_eq!(chat(&nano, &user).await?["cards"][0]["questions"][0]["outdated"], true);
    answer(&app, &user, &nano, &asked).await?;
    assert_eq!(CodingSession::query().count().await?, 0);

    Ok(())
}

/// Otherwise it says that there's no such thing, also to someone who is signed in.
#[laravel::test]
async fn a_nano_knows_what_a_coding_agent_still_needs(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = set_up(&sandbox, false).await?;
    let run = create!(Run {
        room: Room::MAIN,
        nano_id: nano.id,
        user_id: user.id,
        trigger: Trigger::Message,
        prompt: "Have Claude Code look for bugs",
        prompt_saved: true,
        attempts: 1_u32,
        chain: "one",
        status: RunStatus::Running,
        ..
    })
    .await?;
    let told = async |run: &Run| {
        let coding = coding_sessions::for_run(&nano, run).await?;
        let agent = NanoAgent::new(nano.clone(), Gate::new(&user), Browser::Offline).with_abilities(Abilities {
            coding,
            ..Abilities::default()
        });

        Ok::<_, laravel::Error>(agent.instructions())
    };

    let there = told(&run).await?;
    assert!(
        there.contains("- Shop (mara/shop, by Claude Code): The web shop"),
        "{there}"
    );

    CodingWorkplace::query().delete().await?;
    let signed_in = told(&run).await?;
    assert!(
        signed_in.contains("signed in to Claude Code, Codex already"),
        "{signed_in}"
    );
    assert!(
        signed_in.contains("missing is a code workplace for the repository"),
        "{signed_in}"
    );

    CodingComputer::query().delete().await?;
    let nothing = told(&run).await?;
    assert!(
        nothing.contains("your owner signs in to one (Claude Code, Codex, Grok Build, Mistral Vibe)"),
        "{nothing}"
    );

    workplace(&user, "Shop", false).await?;
    app.swap(Sandbox::fake());
    let offline = told(&run).await?;
    assert!(offline.contains("computers have no internet access here"), "{offline}");
    assert!(!offline.contains("start_coding"), "{offline}");

    let routine = Run {
        trigger: Trigger::Routine,
        ..run
    };
    assert!(told(&routine).await?.contains("in your own chat"));

    Ok(())
}

#[laravel::test]
async fn each_workplace_has_its_own_agent(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = set_up(&sandbox, false).await?;
    CodingWorkplace::query().update().agent(CodingAgent::Codex).await?;
    sandbox.go_on(true);
    let fake = NanoAgent::fake()
        .script([starts("Shop"), Reply::text("It’s on it.")])
        .reply("It’s fixed.")
        .script([goes_on(1), Reply::text("I have to start anew.")])
        .script([starts("Shop"), Reply::text("You have to sign in.")])
        .reply("Hi.")
        .prevent_stray_prompts();

    say(&nano, &user, "Fix the cart").await?;
    assert_eq!(chat(&nano, &user).await?["coding"][0]["agent"], "codex");
    let command = sandbox.commands().pop().expect("a command");
    assert!(
        command.contains("codex exec") && !command.contains("claude -p"),
        "{command}"
    );
    over(&sandbox, &nano, "done\nThe secret plan is in.").await?;
    fake.assert_prompted(|prompt| prompt.text().contains("Codex is done."));

    // What one began, another can't go on with, and the owner isn't signed in to this one...
    CodingWorkplace::query().update().agent(CodingAgent::Grok).await?;
    let before = sandbox.commands().len();
    say(&nano, &user, "Now the tests").await?;
    say(&nano, &user, "Then anew").await?;
    assert_eq!(sandbox.commands().len(), before);
    assert_eq!(CodingSession::query().count().await?, 1);

    // Nobody else's model reads what any of them said...
    let other = User::factory().create().await?;
    join(&other, nano.space_id).await?;
    let run = say(&nano, &other, "Hi there").await?;
    let nano = groups::present(&nano, ChatId::Nano(nano.id)).await?.expect("a nano");
    let earlier = history::before(&nano, &run).await?.expect("what came before");
    let earlier = serde_json::to_string(&earlier.before(&[]))?;
    assert!(
        earlier.contains("Codex is over") && !earlier.contains("secret plan"),
        "{earlier}"
    );

    Ok(())
}

#[laravel::test]
async fn what_was_cut_off_as_it_began_is_ended(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = set_up(&sandbox, false).await?;
    sandbox.go_on(true);
    let _fake = NanoAgent::fake()
        .script([starts("Shop"), Reply::text("It’s on it.")])
        .reply("It was cut off.")
        .prevent_stray_prompts();
    let run = say(&nano, &user, "Fix the cart").await?;
    let begins = async |status| {
        CodingSession::query().update().command(Some(String::new())).await?;
        Run::query().filter(Run::id.eq(run.id)).update().status(status).await?;
        coding_sessions::follow().await?;

        Ok::<_, laravel::Error>(sandbox.interrupted_runs().len())
    };

    // It may still begin...
    assert_eq!(begins(RunStatus::Running).await?, 0);
    assert_eq!(begins(RunStatus::Stopped).await?, 1);
    assert_eq!(Run::query().count().await?, 1);
    assert_eq!(begins(RunStatus::Completed).await?, 2);
    settle(&nano).await?;
    assert_eq!(Run::query().count().await?, 2);
    assert_eq!(session().await?.command, None);

    Ok(())
}

#[laravel::test]
async fn only_its_person_reads_how_it_went(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = set_up(&sandbox, false).await?;
    let other = User::factory().create().await?;
    join(&other, nano.space_id).await?;
    sandbox.go_on(true);
    let _fake = NanoAgent::fake()
        .script([starts("Shop"), Reply::text("It’s on it.")])
        .reply("It’s fixed.")
        .reply("Hi.")
        .prevent_stray_prompts();
    say(&nano, &user, "Fix the cart").await?;
    over(&sandbox, &nano, "done\nThe secret plan is in.").await?;
    let run = say(&nano, &other, "Hi there").await?;

    let nano = groups::present(&nano, ChatId::Nano(nano.id)).await?.expect("a nano");
    let earlier = history::before(&nano, &run).await?.expect("what came before");
    let earlier = serde_json::to_string(&earlier.before(&[]))?;
    assert!(
        earlier.contains("Fix the cart") && earlier.contains("Claude Code is over") && !earlier.contains("secret plan"),
        "{earlier}"
    );

    Ok(())
}

#[laravel::test]
async fn someone_sets_up_a_workplace(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;
    let stranger = Nano::factory().of(&User::factory().create().await?).create().await?;
    let given = json!({
        "name": "Shop",
        "agent": "codex",
        "repository": "https://github.com/mara/shop",
        "branch": "",
        "note": null,
        "all_nanos": false,
        "nano_ids": [nano.id, stranger.id],
        "asks": true,
        "follows_pulls": true,
    });
    let save = async |given: &Value| {
        app.post("/settings/coding/workplaces")
            .acting_as(&user)
            .json(given)
            .await
    };

    save(&given).await.assert_redirect_to("/settings/coding");
    let page = app.get("/settings/coding").acting_as(&user).await;
    page.assert_inertia().equals(
        "workplaces",
        json!([{
            "id": 1,
            "name": "Shop",
            "agent": "codex",
            "repository": "mara/shop",
            "branch": null,
            "note": "",
            "all_nanos": false,
            "nano_ids": [nano.id],
            "asks": true,
            "follows_pulls": true,
        }]),
    );

    for (field, value) in [
        ("name", "Shop"),
        ("agent", "emacs"),
        ("repository", "mara/shop; rm -rf /"),
        ("branch", "--upload-pack=x"),
    ] {
        let mut wrong = given.clone();
        wrong["name"] = json!("Other");
        wrong[field] = json!(value);
        save(&wrong).await.assert_invalid(&[field]);
    }

    // Keeping its name is fine...
    let mut changed = given.clone();
    changed["branch"] = json!("next");
    app.put("/settings/coding/workplaces/1")
        .acting_as(&user)
        .json(&changed)
        .await
        .assert_redirect_to("/settings/coding");
    let workplace = CodingWorkplace::find_or_fail(1).await?;
    assert_eq!(workplace.branch.as_deref(), Some("next"));

    Ok(())
}

/// What the next look at a session's steps finds.
fn does(sandbox: &Sandbox, session: &CodingSession, line: u32, steps: &Value) {
    sandbox.answer_once(
        &format!("set -- '{}' '", session.session),
        &format!("not ours\n{}\n", json!({ "line": line, "steps": steps })),
    );
}

async fn opened(app: &Application, user: &User, nano: &Nano, id: u64) -> laravel::Result<Value> {
    let page = app
        .get(format!("/nanos/{}?coding={id}", nano.id))
        .acting_as(user)
        .await
        .assert_inertia()
        .reload_only(&["openedCoding"])
        .await;

    Ok(serde_json::to_value(page.page())?["props"]["openedCoding"].clone())
}

/// All that a nano's model was sent, one for each time it was asked.
fn asked(fake: &AgentFake<NanoAgent>) -> Vec<String> {
    fake.recorded()
        .iter()
        .map(|prompt| format!("{} {:?}", prompt.text, prompt.messages))
        .collect()
}

#[laravel::test]
async fn one_agent_stops_and_the_rest_goes_on(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = set_up(&sandbox, false).await?;
    sandbox.go_on(true);
    let _fake = NanoAgent::fake()
        .script([starts("Shop"), starts("Shop"), Reply::text("Both are on it.")])
        .reply("One is fixed.")
        .reply("Hi.")
        .prevent_stray_prompts();
    say(&nano, &user, "Fix both").await?;
    let sessions = CodingSession::query().order_by(CodingSession::id.asc()).get().await?;
    let [first, second] = sessions.as_slice() else {
        panic!("two sessions")
    };
    let stop = async |user: &User, id| app.post(format!("/coding-sessions/{id}/stop")).acting_as(user).await;

    // The nano is at something of its own meanwhile...
    let own = runs::enqueue(&nano, &user, Trigger::Message, "And the news?").await?;
    Run::query()
        .filter(Run::id.eq(own.id))
        .update()
        .status(RunStatus::Running)
        .await?;
    stop(&user, first.id).await.assert_redirect();

    assert_eq!(sandbox.interrupted_runs(), [(first.mark, Halt::ForGood)]);
    assert_eq!(Run::find_or_fail(own.id).await?.status, RunStatus::Running);
    assert!(CodingSession::find_or_fail(second.id).await?.command.is_some());
    let lines = chat(&nano, &user).await?["coding"].clone();
    assert_eq!(
        (&lines[0]["state"], &lines[1]["state"]),
        (&json!("stopped"), &json!("working"))
    );

    // A second click changes nothing, and nobody is woken for the one that was stopped.
    stop(&user, first.id).await.assert_redirect();
    assert_eq!(sandbox.interrupted_runs().len(), 1);
    Run::query()
        .filter(Run::id.eq(own.id))
        .update()
        .status(RunStatus::Completed)
        .await?;
    let before = Run::query().count().await?;
    over(&sandbox, &nano, "done\nIt’s in.").await?;
    assert_eq!(Run::query().count().await?, before + 1);

    say(&nano, &user, "Hi").await?;
    let lines = chat(&nano, &user).await?["coding"].clone();
    assert_eq!(
        (&lines[0]["state"], &lines[1]["state"]),
        (&json!("stopped"), &json!("done"))
    );

    Ok(())
}

#[laravel::test(app = with_a_server_key)]
async fn a_nano_reads_once_that_one_was_stopped(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake_with_browser());
    let http = client::fake().with("api.anthropic.com/*", anthropic_says("Hello."));
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;
    open_conversation(&nano).await?;
    let session = create!(CodingSession {
        user_id: user.id,
        nano_id: Some(nano.id),
        workplace: "Shop",
        repository: "mara/shop",
        what: "the cart",
        session: "0b6f1c1e-1",
        chain: "chain",
        asked_in: 0_u64,
        turns: 1_u32,
        mark: 1_u64,
        command: Some("7".to_owned()),
        began_at: laravel::now().timestamp(),
    })
    .await?;
    app.post(format!("/coding-sessions/{}/stop", session.id))
        .acting_as(&user)
        .await
        .assert_redirect();

    // All that a model read, as it was really sent...
    let mut told = Vec::new();

    for message in ["Hi", "And now?"] {
        say(&nano, &user, message).await?;
        let sent = http.sent().last().expect("a request").data()["messages"].to_string();
        told.push(
            sent.matches("Your owner stopped Claude Code in session 1 (the cart), in Shop.")
                .count(),
        );
    }

    assert_eq!(told, [1, 0]);

    Ok(())
}

#[laravel::test]
async fn its_person_sees_what_an_agent_does(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = set_up(&sandbox, false).await?;
    sandbox.go_on(true);
    let _fake = NanoAgent::fake()
        .script([starts("Shop"), Reply::text("It’s on it.")])
        .reply("It’s fixed.")
        .prevent_stray_prompts();
    say(&nano, &user, "Fix the cart").await?;
    let session = session().await?;

    does(
        &sandbox,
        &session,
        4,
        &json!([{ "kind": "said", "text": "Let me look." }, { "kind": "ran", "text": "cargo test" }]),
    );
    coding_steps::follow().await?;
    let line = chat(&nano, &user).await?["coding"][0].clone();
    assert_eq!(line["now"], json!({ "kind": "ran", "text": "cargo test" }));
    assert_eq!(line["can"], json!({ "steps": true, "follow_up": true, "stop": true }));

    // The next look goes on from there, also after a restart, and nothing comes twice...
    coding_steps::follow().await?;
    assert!(
        sandbox
            .commands()
            .last()
            .is_some_and(|command| { command.starts_with(&format!("set -- '{}' '4' ", session.session)) })
    );
    does(&sandbox, &session, 4, &json!([{ "kind": "ran", "text": "again" }]));
    coding_steps::follow().await?;

    // What came right before the end is still there after it, and so is the line.
    does(
        &sandbox,
        &session,
        9,
        &json!([{ "kind": "changed", "text": "cart.rs" }]),
    );
    over(&sandbox, &nano, "done\nFixed it.").await?;
    let opened = opened(&app, &user, &nano, session.id).await?;
    let steps: Vec<_> = opened["steps"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|step| step["text"].clone())
        .collect();
    assert_eq!(steps, ["Let me look.", "cargo test", "cart.rs", "Fixed it."]);
    assert_eq!(
        (&opened["state"], &opened["task"]),
        (&json!("done"), &json!("Don't lose the cart"))
    );
    assert_eq!(chat(&nano, &user).await?["coding"][0]["state"], "done");

    // They go after a while, and the line stays.
    app.travel(laravel::time::SignedDuration::from_hours(31 * 24));
    coding_steps::forget_old().await?;
    let opened = self::opened(&app, &user, &nano, session.id).await?;
    assert_eq!((&opened["steps"], &opened["is_forgotten"]), (&json!([]), &json!(true)));

    Ok(())
}

#[laravel::test]
async fn two_looks_at_once_lose_no_step(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = set_up(&sandbox, false).await?;
    sandbox.go_on(true);
    let _fake = NanoAgent::fake()
        .script([starts("Shop"), Reply::text("It’s on it.")])
        .prevent_stray_prompts();
    say(&nano, &user, "Fix the cart").await?;
    let before = session().await?;
    let first = json!([{ "kind": "ran", "text": "cargo test" }]);
    let last = json!([{ "kind": "changed", "text": "cart.rs" }]);
    does(&sandbox, &before, 4, &first);
    coding_steps::catch_up(&before).await?;

    // This one still thinks that nothing was read, so it finds the first step again...
    does(&sandbox, &before, 9, &json!([first[0], last[0]]));
    does(&sandbox, &before, 9, &last);
    coding_steps::catch_up(&before).await?;
    let steps = async || {
        CodingStep::query()
            .order_by(CodingStep::id.asc())
            .pluck(CodingStep::text)
            .await
    };
    assert_eq!(steps().await?, ["cargo test", "cart.rs"]);

    // Nothing comes after the end.
    CodingSession::query().update().ended(Some(Outcome::Done)).await?;
    does(&sandbox, &before, 12, &first);
    coding_steps::catch_up(&before).await?;
    assert_eq!(steps().await?.len(), 2);

    Ok(())
}

#[laravel::test]
async fn a_busy_nano_hears_later_what_its_person_saw(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = set_up(&sandbox, false).await?;
    sandbox.go_on(true);
    let fake = NanoAgent::fake()
        .script([starts("Shop"), Reply::text("It’s on it.")])
        .reply("It’s fixed.")
        .prevent_stray_prompts();
    say(&nano, &user, "Fix the cart").await?;
    let session = session().await?;

    let busy = laravel::resolve::<Runner>()
        .await?
        .reserve(nano.id)
        .expect("a free nano");
    sandbox.answer_commands(&format!("{} done\nFixed it.", session.session));
    sandbox.go_on(false);
    coding_sessions::follow().await?;
    assert_eq!(chat(&nano, &user).await?["coding"][0]["state"], "done");

    // Its computer has forgotten about it by the time the nano is free...
    sandbox.answer_commands("");
    drop(busy);
    coding_sessions::follow().await?;
    settle(&nano).await?;
    fake.assert_prompted(|prompt| {
        prompt.text().contains("Claude Code is done.") && prompt.text().contains("Fixed it.")
    });
    assert_eq!(chat(&nano, &user).await?["coding"][0]["state"], "done");

    Ok(())
}

#[laravel::test]
async fn nobody_else_gets_the_steps(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = set_up(&sandbox, false).await?;
    let other = User::factory().create().await?;
    join(&other, nano.space_id).await?;
    sandbox.go_on(true);
    let fake = NanoAgent::fake()
        .script([starts("Shop"), Reply::text("It’s on it.")])
        .reply("Hi.")
        .prevent_stray_prompts();
    say(&nano, &user, "Fix the cart").await?;
    let session = session().await?;
    does(
        &sandbox,
        &session,
        1,
        &json!([{ "kind": "said", "text": "The secret plan" }]),
    );
    coding_steps::follow().await?;

    let theirs = chat(&nano, &other).await?;
    assert_eq!(theirs["coding"], json!([]));
    assert!(!theirs.to_string().contains("secret plan"));
    app.get(format!("/nanos/{}?coding={}", nano.id, session.id))
        .acting_as(&other)
        .await
        .assert_not_found();
    app.post(format!("/coding-sessions/{}/stop", session.id))
        .acting_as(&other)
        .await
        .assert_forbidden();
    assert!(self::session().await?.command.is_some());

    // Nor does a model that works for them...
    let run = say(&nano, &other, "What does it do?").await?;
    let nano = groups::present(&nano, ChatId::Nano(nano.id)).await?.expect("a nano");
    let earlier = history::before(&nano, &run).await?.expect("what came before");
    assert!(!serde_json::to_string(&earlier.before(&[]))?.contains("secret plan"));
    assert!(asked(&fake).iter().all(|sent| !sent.contains("secret plan")));

    Ok(())
}

#[laravel::test]
async fn an_agent_without_live_steps_has_a_line_too(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano) = set_up(&sandbox, false).await?;
    CodingWorkplace::query().update().agent(CodingAgent::Vibe).await?;
    CodingComputer::query()
        .update()
        .agents(Json(vec![CodingAgent::Vibe]))
        .await?;
    sandbox.go_on(true);
    let _fake = NanoAgent::fake()
        .script([starts("Shop"), Reply::text("It’s on it.")])
        .reply("It’s fixed.")
        .prevent_stray_prompts();
    say(&nano, &user, "Fix the cart").await?;
    let before = sandbox.commands().len();
    coding_steps::follow().await?;

    assert_eq!(sandbox.commands().len(), before);
    let line = chat(&nano, &user).await?["coding"][0].clone();
    assert_eq!(
        (&line["state"], &line["now"], &line["can"]["steps"]),
        (&json!("working"), &Value::Null, &json!(false))
    );
    over(&sandbox, &nano, "done\nFixed it.").await?;
    assert_eq!(
        opened(&app, &user, &nano, session().await?.id).await?["steps"][0]["text"],
        "Fixed it."
    );

    Ok(())
}

/// Answer the card that waits, and give back what it asked.
async fn say_on_card(nano: &Nano, user: &User, yes: bool) -> laravel::Result<Value> {
    let card = chat(nano, user).await?["cards"][0].clone();
    let calls: Vec<String> = card["questions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|question| question["id"].as_str().map(str::to_owned))
        .collect();
    let message = card["message_id"].as_u64().expect("a card");
    assert!(runs::answer(nano, user, message, &calls, yes).await?);
    settle(nano).await?;

    Ok(card)
}

#[laravel::test]
async fn a_nano_sets_up_code_workplaces_once_its_owner_says_yes(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (mut user, nano) = set_up(&sandbox, true).await?;
    CodingWorkplace::query().delete().await?;
    // Not even then may it decide by itself how often it's asked...
    update!(user {
        approval_mode: ApprovalMode::Never
    })
    .await?;
    let pip = Nano::factory()
        .of(&user)
        .state(|nano, _| nano.name("Pip"))
        .create()
        .await?;
    let stranger = User::factory().create().await?;
    workplace(&stranger, "Theirs", false).await?;
    sandbox.go_on(true);
    let _fake = NanoAgent::fake()
        .script([Reply::call(
            "add_code_workplace",
            json!({
                "name": "Web",
                "coding_agent": "codex",
                "repository": "https://github.com/mara/web",
                "only_nanos": [],
                "asks_before_each_task": false,
                "follows_pull_requests": true,
            }),
        )])
        // It can use it right away...
        .script([starts("Web"), Reply::text("It’s on it.")])
        .script([Reply::call(
            "change_code_workplace",
            json!({ "workplace": "Web", "branch": "next", "only_nanos": ["pip"], "asks_before_each_task": true }),
        )])
        .reply("Changed.")
        .script([Reply::call("delete_code_workplace", json!({ "workplace": "Theirs" }))])
        .reply("There is none.")
        .script([Reply::call("delete_code_workplace", json!({ "workplace": "Web" }))])
        .reply("You said no.")
        .prevent_stray_prompts();
    let mine = async || {
        CodingWorkplace::query()
            .with(CodingWorkplace::nanos)
            .filter(CodingWorkplace::user_id.eq(user.id))
            .first()
            .await
    };

    say(&nano, &user, "Have Codex fix the cart in mara/web").await?;
    assert!(mine().await?.is_none());
    say_on_card(&nano, &user, true).await?;
    let made = mine().await?.expect("a workplace");
    assert_eq!(
        (made.name.as_str(), made.agent, made.repository.as_str()),
        ("Web", CodingAgent::Codex, "mara/web")
    );
    assert_eq!((made.all_nanos, made.asks, made.branch), (true, false, None));
    assert!(made.follows_pulls);
    assert_eq!(session().await?.workplace, "Web");

    say(&nano, &user, "Only Pip may, from next, and ask me").await?;
    say_on_card(&nano, &user, true).await?;
    let changed = mine().await?.expect("a workplace");
    assert_eq!(
        (changed.repository.as_str(), changed.agent),
        ("mara/web", CodingAgent::Codex)
    );
    assert_eq!((changed.all_nanos, changed.asks), (false, true));
    // What it said nothing about stays...
    assert!(changed.follows_pulls);
    assert_eq!(changed.branch.as_deref(), Some("next"));
    assert_eq!(changed.nanos.iter().map(|nano| nano.id).collect::<Vec<_>>(), [pip.id]);

    // Nobody's nano finds someone else's, and a no is a no...
    say(&nano, &user, "Delete Theirs").await?;
    say_on_card(&nano, &user, true).await?;
    say(&nano, &user, "Delete Web").await?;
    say_on_card(&nano, &user, false).await?;
    assert_eq!(CodingWorkplace::query().count().await?, 2);

    Ok(())
}

#[laravel::test]
async fn someone_picks_from_their_repositories(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;
    let state = async |user: &User, state: &str| {
        let page = app.get("/settings/coding").acting_as(user).await;
        page.assert_inertia()
            .missing("repositories")
            .reload_only(&["repositories"])
            .await
            .equals("repositories.state", state);
    };
    state(&user, "not_connected").await;

    let secret = laravel::crypt::encrypt_string("ghp_secret")?;
    let server = McpServer::factory()
        .for_(McpServer::user, &user)
        .state(move |server, _| {
            server
                .address("https://api.githubcopilot.com/mcp/")
                .sign_in(SignIn::Token)
                .encrypted_secret(Some(secret.clone()))
                .all_nanos(false)
        })
        .create()
        .await?;
    let _github = client::fake()
        .with("https://api.github.com/user/repos*", |request: &Request| {
            assert_eq!(request.header("authorization"), Some("Bearer ghp_secret"));

            // A full page means that there may be more...
            let url = request.url();
            let found: Vec<Value> = if url.ends_with("&page=1") {
                (0..100)
                    .map(|at| json!({ "full_name": format!("mara/r{at}"), "private": at == 0, "description": "Hi" }))
                    .collect()
            } else if url.ends_with("&page=2") {
                vec![json!({ "full_name": "mara/last", "private": false })]
            } else {
                Vec::new()
            };

            client::response().json(&found)
        })
        .prevent_stray_requests();

    app.get("/settings/coding")
        .acting_as(&user)
        .await
        .assert_inertia()
        .reload_only(&["repositories"])
        .await
        .has_count("repositories.repositories", 101)
        .equals(
            "repositories.repositories.0",
            json!({ "name": "mara/r0", "private": true }),
        )
        .equals("repositories.on_computers", false);
    state(&User::factory().create().await?, "not_connected").await;

    // A nano only sees what its owner lets it use...
    let seen = async || github_access::repositories(&user, Some(&nano)).await;
    assert!(matches!(seen().await?, Repositories::NotConnected));
    McpServer::query()
        .filter(McpServer::id.eq(server.id))
        .update()
        .all_nanos(true)
        .await?;
    assert!(matches!(seen().await?, Repositories::Found { .. }));

    Ok(())
}
