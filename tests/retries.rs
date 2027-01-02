//! What a run does when its model doesn't answer.

use std::sync::{Arc, Mutex};

use app::actions::nanos::open_conversation;
use app::actions::{nano_choices, quiet_chats, runs, special_models};
use app::models::{
    ApprovalMode, ModelConnection, Nano, Provider, Room, Run, RunStatus, Specialty, Subagent, SubagentKind, Trigger,
    User,
};
use app::services::sandbox::Sandbox;
use app::testing::settle;
use laravel::db;
use laravel::http::client::{self, FakeResponse, Request};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::Value;

type Asked = Arc<Mutex<Vec<Value>>>;

/// A nano whose owner has a model, and another one as a backup if they picked it.
async fn nano(with_backup: bool) -> laravel::Result<(User, Nano)> {
    let mut user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).trusted().create().await?;
    open_conversation(&nano).await?;

    let connection = async || {
        ModelConnection::factory()
            .for_(ModelConnection::user, &user)
            .create()
            .await
    };
    let main = connection().await?;
    let backup = connection().await?;
    assert_eq!(main.provider, Provider::Anthropic);
    nano_choices::set_model(&nano, &user, Some((main.id, "claude-a".to_owned()))).await?;

    if with_backup {
        update!(user {
            backup_connection_id: Some(backup.id),
            backup_model_name: Some("claude-b".to_owned()),
        })
        .await?;
    }

    Ok((user, nano))
}

fn event(data: &Value) -> String {
    format!("event: {}\ndata: {data}\n\n", data["type"].as_str().unwrap_or_default())
}

/// An answer, or only its beginning if it breaks off.
fn answer(block: Value, delta: Value, stop: Option<&str>) -> FakeResponse {
    let mut events = vec![
        json!({ "type": "message_start", "message": {
            "id": "m", "type": "message", "role": "assistant", "content": [],
            "usage": { "input_tokens": 1, "output_tokens": 1 }
        } }),
        json!({ "type": "content_block_start", "index": 0, "content_block": block }),
        json!({ "type": "content_block_delta", "index": 0, "delta": delta }),
    ];

    if let Some(stop) = stop {
        events.extend([
            json!({ "type": "content_block_stop", "index": 0 }),
            json!({ "type": "message_delta", "delta": { "stop_reason": stop }, "usage": { "output_tokens": 1 } }),
            json!({ "type": "message_stop" }),
        ]);
    }

    client::response()
        .header("content-type", "text/event-stream")
        .body(events.iter().map(event).collect::<String>())
}

fn says(text: &str, stop: Option<&str>) -> FakeResponse {
    answer(
        json!({ "type": "text", "text": "" }),
        json!({ "type": "text_delta", "text": text }),
        stop,
    )
}

fn runs_command(command: &str) -> FakeResponse {
    answer(
        json!({ "type": "tool_use", "id": format!("call_{command}"), "name": "run_command", "input": {} }),
        json!({ "type": "input_json_delta", "partial_json": json!({ "command": command }).to_string() }),
        Some("tool_use"),
    )
}

fn refuses(status: u16, message: &str) -> FakeResponse {
    client::response().status(status).json(json!({
        "type": "error", "error": { "type": "some_error", "message": message }
    }))
}

/// A model that gives these answers by the number of the request, and what it was asked.
fn model(answers: impl Fn(usize, &Value) -> FakeResponse + Send + Sync + 'static) -> (client::HttpFake, Asked) {
    let asked = Asked::default();
    let seen = Arc::clone(&asked);
    let fake = client::fake().with("*", move |request: &Request| {
        let request = request.json::<Value>().expect("json");
        let mut seen = seen.lock().expect("lock");
        seen.push(request.clone());

        answers(seen.len(), &request)
    });

    (fake, asked)
}

async fn work(user: &User, nano: &Nano) -> laravel::Result<Run> {
    let run = runs::enqueue(nano, user, Trigger::Message, "Water the plants").await?;
    settle(nano).await?;

    Run::find_or_fail(run.id).await
}

fn models(asked: &Asked) -> Vec<String> {
    let asked = asked.lock().expect("lock");

    asked
        .iter()
        .map(|request| request["model"].as_str().unwrap_or_default().to_owned())
        .collect()
}

#[laravel::test]
async fn a_busy_model_is_asked_again_and_nothing_happens_twice(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(false).await?;
    let sandbox = app.swap(Sandbox::fake());
    let (_model, asked) = model(|time, _| match time {
        1 | 3 | 4 => refuses(529, "Overloaded"),
        2 => runs_command("water"),
        5 => refuses(503, "no"),
        _ => says("All watered.", Some("end_turn")),
    });

    let run = work(&user, &nano).await?;

    assert_eq!((run.status, run.error), (RunStatus::Completed, None));
    assert_eq!(sandbox.commands(), ["water"]);
    let asked = asked.lock().expect("lock");
    assert_eq!(asked.len(), 6);
    // What was asked is there once, however often it was sent...
    let last = asked[5]["messages"].to_string();
    assert_eq!(last.matches("Water the plants").count(), 1);
    assert_eq!(last.matches("tool_result").count(), 1);

    Ok(())
}

#[laravel::test]
async fn a_message_ends_a_look_back_that_is_under_way(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(false).await?;
    app.swap(Sandbox::fake());
    // It would try again after the pause that was asked for, and the message comes before that...
    let (_model, asked) = model(|_, request| {
        if request["messages"].to_string().contains("Water the plants") {
            says("All watered.", Some("end_turn"))
        } else {
            refuses(529, "Overloaded").header("retry-after", "30")
        }
    });
    quiet_chats::look_back(&nano, &user, Trigger::Learning).await?;

    while asked.lock().expect("lock").is_empty() {
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }

    let run = work(&user, &nano).await?;

    assert_eq!((run.status, run.error), (RunStatus::Completed, None));
    let look = Run::query()
        .filter(Run::trigger.eq(Trigger::Learning))
        .first_or_fail()
        .await?;
    assert_eq!((look.status, look.quiet), (RunStatus::Stopped, true));
    let asked = asked.lock().expect("lock");
    assert_eq!(asked.len(), 2);
    let tools = asked[0]["tools"].as_array().expect("tools");
    assert_eq!(tools.len(), 9);
    assert!(!asked[1]["messages"].to_string().contains("The chat has gone quiet"));

    Ok(())
}

#[laravel::test]
async fn it_gives_up_after_three_more_tries(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(false).await?;
    app.swap(Sandbox::fake());
    let (_model, asked) = model(|_, _| refuses(529, "Overloaded"));

    let run = work(&user, &nano).await?;

    assert_eq!(run.status, RunStatus::Failed);
    assert!(run.error.expect("a reason").contains("having trouble"));
    assert_eq!(asked.lock().expect("lock").len(), 4);

    Ok(())
}

#[laravel::test]
async fn an_answer_that_broke_off_is_written_again(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(false).await?;
    app.swap(Sandbox::fake());
    let (_model, asked) = model(|time, _| match time {
        1 => says("The plants are", None),
        _ => says("The plants are watered.", Some("end_turn")),
    });

    let run = work(&user, &nano).await?;

    assert_eq!((run.status, run.error), (RunStatus::Completed, None));
    let asked = asked.lock().expect("lock");
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[1]["messages"].to_string().matches("Water the plants").count(), 1);

    Ok(())
}

#[laravel::test]
async fn a_model_that_says_nothing_is_asked_again(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(false).await?;
    app.swap(Sandbox::fake());
    let (_model, asked) = model(|time, _| match time {
        1 => says("", Some("end_turn")),
        // A page of some server in between...
        2 => client::response().body("<html>Please wait</html>"),
        3 => says(" ", Some("max_tokens")),
        _ => says("All watered.", Some("end_turn")),
    });

    let run = work(&user, &nano).await?;

    assert_eq!((run.status, run.error), (RunStatus::Completed, None));
    let asked = asked.lock().expect("lock");
    assert_eq!(asked.len(), 4);
    let messages = asked[3]["messages"].as_array().expect("messages");
    assert!(
        messages.iter().all(|message| message["role"] == json!("user")),
        "{messages:?}"
    );
    assert_eq!(asked[3]["messages"].to_string().matches("Water the plants").count(), 1);

    Ok(())
}

#[laravel::test]
async fn one_that_never_says_anything_makes_way_for_the_backup(app: Application) -> laravel::Result<()> {
    for with_backup in [true, false] {
        let (user, nano) = nano(with_backup).await?;
        app.swap(Sandbox::fake());
        let (_model, asked) = model(|_, request| match request["model"].as_str() {
            Some("claude-a") => says("", Some("end_turn")),
            _ => says("All watered.", Some("end_turn")),
        });

        let run = work(&user, &nano).await?;

        assert_eq!(asked.lock().expect("lock").len(), 4 + usize::from(with_backup));
        if with_backup {
            assert_eq!((run.status, run.error), (RunStatus::Completed, None));
        } else {
            assert_eq!(run.status, RunStatus::Failed);
            assert!(run.error.expect("a reason").contains("answered with nothing"));
        }
    }

    Ok(())
}

#[laravel::test]
async fn work_that_ends_without_a_word_is_done(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(false).await?;
    let sandbox = app.swap(Sandbox::fake());
    let (_model, asked) = model(|time, _| match time {
        1 => runs_command("water"),
        _ => says("", Some("end_turn")),
    });

    assert_eq!(work(&user, &nano).await?.status, RunStatus::Completed);
    assert_eq!(sandbox.commands(), ["water"]);
    assert_eq!(asked.lock().expect("lock").len(), 2);

    Ok(())
}

#[laravel::test]
async fn work_from_before_a_restart_counts_too(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(false).await?;
    let sandbox = app.swap(Sandbox::fake());
    let (_model, asked) = model(|time, _| match time {
        1 => runs_command("water"),
        _ => says("", Some("end_turn")),
    });
    let run = work(&user, &nano).await?;

    db::table("runs")
        .filter(db::col("id").eq(run.id))
        .update(db::values! { status: "running" })
        .await?;
    app.tick("recover-runs").await?;
    settle(&nano).await?;

    let run = Run::find_or_fail(run.id).await?;
    assert_eq!((run.status, run.error), (RunStatus::Completed, None));
    assert_eq!(sandbox.commands(), ["water"]);
    assert_eq!(asked.lock().expect("lock").len(), 3);

    Ok(())
}

#[laravel::test]
async fn the_backup_goes_on_where_the_model_stopped(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(true).await?;
    let sandbox = app.swap(Sandbox::fake());
    let (_model, asked) = model(|time, request| match (time, request["model"].as_str()) {
        (1, _) => runs_command("water"),
        (_, Some("claude-a")) => refuses(529, "Overloaded"),
        _ => says("All watered.", Some("end_turn")),
    });

    let run = work(&user, &nano).await?;

    assert_eq!((run.status, run.error), (RunStatus::Completed, None));
    assert_eq!(sandbox.commands(), ["water"]);
    assert_eq!(
        models(&asked),
        ["claude-a", "claude-a", "claude-a", "claude-a", "claude-a", "claude-b"]
    );
    let asked = asked.lock().expect("lock");
    let last = asked[5]["messages"].to_string();
    assert!(last.contains("Water the plants") && last.contains("tool_result"));

    Ok(())
}

#[laravel::test]
async fn a_key_that_no_longer_works_goes_to_the_backup_at_once(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(true).await?;
    app.swap(Sandbox::fake());
    let (_model, asked) = model(|_, request| match request["model"].as_str() {
        Some("claude-a") => refuses(401, "bad key"),
        _ => refuses(401, "this one too"),
    });

    let run = work(&user, &nano).await?;

    assert_eq!(run.status, RunStatus::Failed);
    assert_eq!(models(&asked), ["claude-a", "claude-b"]);

    Ok(())
}

#[laravel::test]
async fn without_a_backup_nobody_else_gets_to_read_it(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(false).await?;
    app.swap(Sandbox::fake());
    let (_model, asked) = model(|_, _| refuses(401, "bad key"));

    assert_eq!(work(&user, &nano).await?.status, RunStatus::Failed);
    assert_eq!(models(&asked), ["claude-a"]);

    Ok(())
}

#[laravel::test]
async fn a_request_that_was_turned_down_is_not_sent_again(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(true).await?;
    app.swap(Sandbox::fake());
    let (_model, asked) = model(|_, _| refuses(400, "messages: something odd"));

    let run = work(&user, &nano).await?;

    assert_eq!(run.status, RunStatus::Failed);
    assert!(!run.error.expect("a reason").contains("odd"));
    assert_eq!(models(&asked), ["claude-a"]);

    Ok(())
}

#[laravel::test]
async fn someone_picks_and_removes_their_backup(app: Application) -> laravel::Result<()> {
    let (user, _) = nano(false).await?;
    let connection = ModelConnection::query()
        .filter(ModelConnection::user_id.eq(user.id))
        .first()
        .await?
        .expect("a connection");
    let stranger = User::factory().create().await?;
    let choice = json!({ "connection_id": connection.id, "model": "claude-b" });

    app.put("/settings/backup-model")
        .acting_as(&stranger)
        .json(choice.clone())
        .await
        .assert_not_found();
    app.put("/settings/backup-model")
        .acting_as(&user)
        .json(choice)
        .await
        .assert_redirect();
    let user = User::find_or_fail(user.id).await?;
    app.get("/settings/models")
        .acting_as(&user)
        .await
        .assert_inertia()
        .component("Settings/Models")
        .equals("backupModel.name", "claude-b");

    // It goes with its connection...
    app.delete(format!("/settings/models/{}", connection.id))
        .acting_as(&user)
        .await
        .assert_redirect();
    let user = User::find_or_fail(user.id).await?;
    assert_eq!((user.backup_connection_id, user.backup_model_name), (None, None));

    Ok(())
}

#[laravel::test]
async fn someone_picks_and_removes_their_model_for_reviews(app: Application) -> laravel::Result<()> {
    let (user, _) = nano(false).await?;
    let connection = ModelConnection::query()
        .filter(ModelConnection::user_id.eq(user.id))
        .first_or_fail()
        .await?;
    let stranger = User::factory().create().await?;
    let choose = async |who: &User, choice: Value| {
        app.put("/settings/special-models/review")
            .acting_as(who)
            .json(choice)
            .await
    };
    let picked = async || {
        let page = app.get("/settings/models").acting_as(&user).await;

        page.assert_inertia()
            .prop("specialModels.review")
            .cloned()
            .unwrap_or_default()
    };
    let choice = |model: &str| json!({ "connection_id": connection.id, "model": model });

    choose(&stranger, choice("claude-r")).await.assert_not_found();
    assert_eq!(picked().await, Value::Null);

    choose(&user, choice("claude-r")).await.assert_redirect();
    choose(&user, choice("claude-s")).await.assert_redirect();
    assert_eq!(picked().await["name"], "claude-s");

    choose(&user, json!({ "connection_id": null, "model": null }))
        .await
        .assert_redirect();
    assert_eq!(picked().await, Value::Null);

    // It goes with its connection...
    choose(&user, choice("claude-r")).await.assert_redirect();
    app.delete(format!("/settings/models/{}", connection.id))
        .acting_as(&user)
        .await
        .assert_redirect();
    assert!(special_models::of(&user, Specialty::Review).await?.is_none());

    app.put("/settings/special-models/anything")
        .acting_as(&user)
        .json(json!({}))
        .await
        .assert_not_found();

    Ok(())
}

/// Give a subagent of this kind something to do.
async fn task(user: &User, nano: &Nano, kind: SubagentKind) -> laravel::Result<Run> {
    let conversation_id = laravel::str::uuid7().to_string();
    open_conversation(&Nano {
        conversation_id: conversation_id.clone(),
        ..nano.clone()
    })
    .await?;
    let subagent = create!(Subagent {
        room: Room::MAIN,
        nano_id: nano.id,
        user_id: user.id,
        conversation_id: conversation_id,
        name: "Plants",
        kind: kind,
    })
    .await?;
    let run = create!(Run {
        room: Room::MAIN,
        nano_id: nano.id,
        user_id: user.id,
        subagent_id: subagent.id,
        trigger: Trigger::Subagent,
        status: RunStatus::Queued,
        prompt: "Look at the plants",
        prompt_saved: false,
        attempts: 0_u32,
    })
    .await?;
    runs::start(nano).await?;
    settle(nano).await?;

    Run::find_or_fail(run.id).await
}

#[laravel::test]
async fn a_review_goes_to_the_model_for_that_and_then_to_the_backup(app: Application) -> laravel::Result<()> {
    for (picks, answers) in [(true, true), (true, false), (false, true)] {
        let (user, nano) = nano(true).await?;
        app.swap(Sandbox::fake());
        let (_model, asked) = model(move |_, request| match request["model"].as_str() {
            Some("claude-r") if !answers => refuses(401, "invalid x-api-key"),
            _ => says("The fern is dry.", Some("end_turn")),
        });

        if picks {
            let connection = ModelConnection::query()
                .filter(ModelConnection::user_id.eq(user.id))
                .first_or_fail()
                .await?;
            special_models::set(&user, Specialty::Review, Some((connection.id, "claude-r".to_owned()))).await?;
        }

        let run = task(&user, &nano, SubagentKind::Review).await?;
        assert_eq!((run.status, run.error), (RunStatus::Completed, None));

        let asked = asked.lock().expect("lock");
        let reviews: Vec<_> = asked
            .iter()
            .filter(|request| request["system"].to_string().contains("You review work"))
            .collect();
        let models: Vec<_> = reviews.iter().map(|request| request["model"].clone()).collect();
        assert_eq!(
            models,
            match (picks, answers) {
                (true, true) => vec!["claude-r"],
                (true, false) => vec!["claude-r", "claude-b"],
                _ => vec!["claude-a"],
            }
        );

        // It can look, and has nothing to change a file with...
        let tools = reviews[0]["tools"].to_string();
        assert!(tools.contains("\"read_file\""));
        assert!(!tools.contains("\"write_file\"") && !tools.contains("\"edit_file\""));
    }

    Ok(())
}

/// Pick a model for this kind of work, from the connection someone has.
async fn pick(user: &User, specialty: Specialty, model: &str) -> laravel::Result<()> {
    let connection = ModelConnection::query()
        .filter(ModelConnection::user_id.eq(user.id))
        .first_or_fail()
        .await?;

    special_models::set(user, specialty, Some((connection.id, model.to_owned()))).await
}

#[laravel::test]
async fn code_and_texts_go_to_the_models_for_them(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(true).await?;
    app.swap(Sandbox::fake());
    pick(&user, Specialty::Coding, "claude-c").await?;
    pick(&user, Specialty::Writing, "claude-w").await?;

    for (kind, model_name, told) in [
        (SubagentKind::Coding, "claude-c", "Before you change code"),
        (
            SubagentKind::Writing,
            "claude-w",
            "You write texts that people will read",
        ),
        (SubagentKind::General, "claude-a", "Before you change code"),
    ] {
        let (_model, asked) = model(|_, _| says("The fern is dry.", Some("end_turn")));
        let run = task(&user, &nano, kind).await?;
        assert_eq!((run.status, run.error), (RunStatus::Completed, None));
        let subagent = Subagent::find_or_fail(run.subagent_id.expect("a subagent")).await?;
        assert_eq!(subagent.model_name.as_deref(), Some(model_name));

        let asked = asked.lock().expect("lock");
        let first = asked
            .iter()
            .find(|request| request["system"].to_string().contains("You are a subagent"))
            .expect("its request");
        assert_eq!(first["model"], model_name);
        assert!(first["system"].to_string().contains(told));
    }

    Ok(())
}

#[laravel::test]
async fn a_coder_that_cannot_save_files_hands_over_its_code(app: Application) -> laravel::Result<()> {
    for (mode, saves) in [(ApprovalMode::Never, true), (ApprovalMode::Auto, false)] {
        let (user, nano) = nano(false).await?;
        app.swap(Sandbox::fake());
        nano_choices::set_mode(&nano, &user, Some(mode)).await?;
        let (_model, asked) = model(|_, _| says("Here it is.", Some("end_turn")));
        task(&user, &nano, SubagentKind::Coding).await?;

        let asked = asked.lock().expect("lock");
        let first = asked
            .iter()
            .find(|request| request["system"].to_string().contains("You are a subagent"))
            .expect("its request");
        assert_eq!(first["tools"].to_string().contains("\"write_file\""), saves);
        assert_eq!(
            !first["system"].to_string().contains("You can't change files now"),
            saves
        );
    }

    Ok(())
}

#[laravel::test]
async fn a_subagent_shows_the_backup_that_did_its_work(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano(true).await?;
    app.swap(Sandbox::fake());
    pick(&user, Specialty::Writing, "claude-w").await?;
    let (_model, _asked) = model(|_, request| match request["model"].as_str() {
        Some("claude-w") => refuses(401, "invalid x-api-key"),
        _ => says("The fern is dry.", Some("end_turn")),
    });

    let run = task(&user, &nano, SubagentKind::Writing).await?;
    let subagent = Subagent::find_or_fail(run.subagent_id.expect("a subagent")).await?;
    assert_eq!(subagent.model_name.as_deref(), Some("claude-b"));

    Ok(())
}

#[laravel::test]
async fn a_nano_hears_of_each_kind_of_work_that_has_a_model(app: Application) -> laravel::Result<()> {
    let kinds = [
        (Specialty::Coding, "picked a model of its own for code"),
        (Specialty::Writing, "picked a model of its own for writing"),
        (Specialty::Review, "picked a model of its own for reviews"),
    ];

    for picked in [
        None,
        Some(Specialty::Coding),
        Some(Specialty::Writing),
        Some(Specialty::Review),
    ] {
        let (user, nano) = nano(false).await?;
        app.swap(Sandbox::fake());
        let (_model, asked) = model(|_, _| says("All watered.", Some("end_turn")));

        if let Some(specialty) = picked {
            pick(&user, specialty, "claude-r").await?;
        }

        work(&user, &nano).await?;

        let asked = asked.lock().expect("lock");
        assert_eq!(asked[0]["model"], "claude-a");

        for (specialty, words) in kinds {
            let says_so = asked[0]["system"].to_string().contains(words);
            assert_eq!(says_so, picked == Some(specialty), "{words} with {picked:?}");
        }
    }

    Ok(())
}
