//! How much a model is told to think.

use std::sync::{Arc, Mutex};

use app::actions::nanos::open_conversation;
use app::actions::{nano_choices, runs};
use app::models::{ApprovalMode, Effort, ModelConnection, Nano, Provider, Trigger, User};
use app::services::sandbox::Sandbox;
use app::testing::settle;
use laravel::http::client::{self, FakeResponse, Request};
use laravel::model::update;
use laravel::testing::prelude::*;
use serde_json::Value;

type Asked = Arc<Mutex<Vec<Value>>>;

fn with_list() -> Application {
    app::testing::configure()
        .with_env("MODEL_LIST_URL", "https://models.test/api.json")
        .create()
}

async fn nano(provider: Provider, model: &str) -> laravel::Result<(User, Nano, ModelConnection)> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).trusted().create().await?;
    open_conversation(&nano).await?;
    let connection = ModelConnection::factory()
        .for_(ModelConnection::user, &user)
        .state(move |connection, _| connection.provider(provider))
        .create()
        .await?;
    nano_choices::set_model(&nano, &user, Some((connection.id, model.to_owned()))).await?;

    Ok((user, nano, connection))
}

fn answer(block: &Value, delta: &Value, stop: &str) -> FakeResponse {
    let events = [
        json!({ "type": "message_start", "message": {
            "id": "m", "type": "message", "role": "assistant", "content": [],
            "usage": { "input_tokens": 1, "output_tokens": 1 }
        } }),
        json!({ "type": "content_block_start", "index": 0, "content_block": block }),
        json!({ "type": "content_block_delta", "index": 0, "delta": delta }),
        json!({ "type": "content_block_stop", "index": 0 }),
        json!({ "type": "message_delta", "delta": { "stop_reason": stop }, "usage": { "output_tokens": 1 } }),
        json!({ "type": "message_stop" }),
    ];
    let body: String = events
        .iter()
        .map(|event| {
            format!(
                "event: {}\ndata: {event}\n\n",
                event["type"].as_str().unwrap_or_default()
            )
        })
        .collect();

    client::response()
        .header("content-type", "text/event-stream")
        .body(body)
}

fn says(text: &str) -> FakeResponse {
    answer(
        &json!({ "type": "text", "text": "" }),
        &json!({ "type": "text_delta", "text": text }),
        "end_turn",
    )
}

/// Models that give these answers by the number of the request, and what they were asked.
fn models(answers: impl Fn(usize) -> FakeResponse + Send + Sync + 'static) -> (client::HttpFake, Asked) {
    let takes = |values: Value| json!({ "reasoning_options": [{ "type": "effort", "values": values }] });
    let list = json!({
        "anthropic": { "models": {
            "claude-a": takes(json!(["low", "medium", "high", "max"])),
            "claude-b": takes(json!(["low", "medium", "high"])),
            "claude-old": { "reasoning_options": [{ "type": "budget_tokens", "min": 1024 }] },
        } },
        "openai": { "models": { "gpt-pro": takes(json!(["medium", "high"])) } },
    });
    let asked = Asked::default();
    let seen = Arc::clone(&asked);
    let fake = client::fake()
        .with("https://models.test/*", client::response().json(list))
        .with("*", move |request: &Request| {
            let mut seen = seen.lock().expect("lock");
            seen.push(request.json::<Value>().expect("json"));

            answers(seen.len())
        });

    (fake, asked)
}

async fn work(user: &User, nano: &Nano) -> laravel::Result<()> {
    runs::enqueue(nano, user, Trigger::Message, "Water the plants").await?;

    settle(nano).await
}

/// The model and effort of each request to Anthropic.
fn told(asked: &Asked) -> Vec<(String, Option<String>)> {
    let asked = asked.lock().expect("lock");
    let text = |value: &Value| value.as_str().map(str::to_owned);

    asked
        .iter()
        .map(|request| {
            assert_eq!(request["thinking"], Value::Null, "it never turns thinking on or off");

            (
                text(&request["model"]).expect("a model"),
                text(&request["output_config"]["effort"]),
            )
        })
        .collect()
}

fn asked_with(model: &str, effort: Option<&str>) -> (String, Option<String>) {
    (model.to_owned(), effort.map(str::to_owned))
}

#[laravel::test]
async fn someone_chooses_when_long_chats_are_summed_up(app: Application) -> laravel::Result<()> {
    let id = User::factory().create().await?.id;
    let choose = async |at: Value| -> laravel::Result<_> {
        let user = User::find_or_fail(id).await?;
        let answer = app
            .put("/settings/summaries")
            .acting_as(&user)
            .json(json!({ "at": at }))
            .await;

        Ok(answer)
    };
    let summaries = async || -> laravel::Result<Value> {
        let user = User::find_or_fail(id).await?;
        let page = app.get("/settings/models").acting_as(&user).await;

        Ok(page.assert_inertia().page().props["summaries"].clone())
    };

    let automatic = summaries().await?;
    assert_eq!(automatic["at"], Value::Null);
    assert_eq!(automatic["points"][0], json!({ "at": null, "tokens": 76_800 }));
    assert_eq!(automatic["points"][1], json!({ "at": 20, "tokens": 40_000 }));

    choose(json!(50)).await?.assert_redirect_to("/settings/models");
    assert_eq!(summaries().await?["at"], 50);

    for wrong in [10, 90] {
        choose(json!(wrong)).await?.assert_invalid(&["at"]);
    }

    choose(Value::Null).await?.assert_redirect_to("/settings/models");
    assert_eq!(summaries().await?["at"], Value::Null);

    Ok(())
}

#[laravel::test(app = with_list)]
async fn a_nanos_own_effort_wins_over_the_account(_app: Application) -> laravel::Result<()> {
    let (mut user, nano, _) = nano(Provider::Anthropic, "claude-a").await?;
    let (_models, asked) = models(|_| says("Done."));

    work(&user, &nano).await?;
    update!(user {
        effort: Some(Effort::High)
    })
    .await?;
    work(&user, &nano).await?;
    nano_choices::set_effort(&nano, &user, Some(Effort::Low)).await?;
    work(&user, &nano).await?;

    assert_eq!(
        told(&asked),
        [
            asked_with("claude-a", None),
            asked_with("claude-a", Some("high")),
            asked_with("claude-a", Some("low")),
        ]
    );

    Ok(())
}

#[laravel::test(app = with_list)]
async fn a_model_that_cannot_be_told_is_not(_app: Application) -> laravel::Result<()> {
    let (_models, asked) = models(|_| says("Done."));

    for model in ["claude-old", "claude-nobody-knows"] {
        let (user, nano, _) = nano(Provider::Anthropic, model).await?;
        nano_choices::set_effort(&nano, &user, Some(Effort::High)).await?;
        work(&user, &nano).await?;
    }

    assert_eq!(
        told(&asked),
        [asked_with("claude-old", None), asked_with("claude-nobody-knows", None)]
    );

    Ok(())
}

#[laravel::test(app = with_list)]
async fn openai_is_only_told_what_the_model_takes(_app: Application) -> laravel::Result<()> {
    let (user, nano, _) = nano(Provider::OpenAi, "gpt-pro").await?;
    let (_models, asked) = models(|_| {
        client::response()
            .status(400)
            .json(json!({ "error": { "message": "No." } }))
    });

    for effort in [Effort::High, Effort::Low] {
        nano_choices::set_effort(&nano, &user, Some(effort)).await?;
        work(&user, &nano).await?;
    }

    let asked = asked.lock().expect("lock");
    let efforts: Vec<_> = asked.iter().map(|request| &request["reasoning"]["effort"]).collect();
    assert_eq!(efforts, [&json!("high"), &Value::Null]);

    Ok(())
}

#[laravel::test(app = with_list)]
async fn checking_a_call_takes_little_effort(app: Application) -> laravel::Result<()> {
    let (mut user, nano, connection) = nano(Provider::Anthropic, "claude-a").await?;
    let _sandbox = app.swap(Sandbox::fake());
    nano_choices::set_mode(&nano, &user, Some(ApprovalMode::Auto)).await?;
    update!(user {
        effort: Some(Effort::High),
        approval_connection_id: Some(connection.id),
        approval_model_name: Some("claude-b".to_owned()),
    })
    .await?;
    let (_models, asked) = models(|time| match time {
        1 => answer(
            &json!({ "type": "tool_use", "id": "call_1", "name": "run_command", "input": {} }),
            &json!({ "type": "input_json_delta", "partial_json": r#"{"command":"ls"}"# }),
            "tool_use",
        ),
        // The checking model's answer isn't streamed...
        2 => client::response().json(json!({
            "id": "m", "type": "message", "role": "assistant", "model": "claude-b", "stop_reason": "end_turn",
            "content": [{ "type": "text", "text": r#"{"decision":"pass","reason":"Fine."}"# }],
            "usage": { "input_tokens": 1, "output_tokens": 1 }
        })),
        _ => says("Done."),
    });

    work(&user, &nano).await?;

    assert_eq!(
        told(&asked),
        [
            asked_with("claude-a", Some("high")),
            asked_with("claude-b", Some("low")),
            asked_with("claude-a", Some("high")),
        ]
    );

    Ok(())
}

#[laravel::test(app = with_list)]
async fn the_backup_thinks_as_much_as_its_model_takes(_app: Application) -> laravel::Result<()> {
    let (mut user, nano, _) = nano(Provider::Anthropic, "claude-old").await?;
    nano_choices::set_effort(&nano, &user, Some(Effort::Medium)).await?;
    let backup = ModelConnection::factory()
        .for_(ModelConnection::user, &user)
        .create()
        .await?;
    update!(user {
        backup_connection_id: Some(backup.id),
        backup_model_name: Some("claude-b".to_owned()),
    })
    .await?;
    let (_models, asked) = models(|time| match time {
        1 => client::response().status(401).json(json!({
            "type": "error", "error": { "type": "authentication_error", "message": "invalid x-api-key" }
        })),
        _ => says("Done."),
    });

    work(&user, &nano).await?;

    assert_eq!(
        told(&asked),
        [asked_with("claude-old", None), asked_with("claude-b", Some("medium"))]
    );

    Ok(())
}

#[laravel::test]
async fn effort_is_picked_for_all_nanos_or_one(app: Application) -> laravel::Result<()> {
    let (user, nano, _) = nano(Provider::Anthropic, "claude-a").await?;

    app.put("/settings/effort")
        .acting_as(&user)
        .json(json!({ "effort": "high" }))
        .await
        .assert_redirect();
    app.patch(format!("/nanos/{}", nano.id))
        .acting_as(&user)
        .json(json!({ "effort": "low" }))
        .await
        .assert_redirect();

    let user = User::find_or_fail(user.id).await?;
    app.get(format!("/nanos/{}", nano.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("mainModel.effort", "high")
        .equals("nano.effort", "low");

    app.put("/settings/effort")
        .acting_as(&user)
        .json(json!({ "effort": null }))
        .await
        .assert_redirect();
    app.patch(format!("/nanos/{}", nano.id))
        .acting_as(&user)
        .json(json!({ "effort": null }))
        .await
        .assert_redirect();

    assert_eq!(User::find_or_fail(user.id).await?.effort, None);
    assert_eq!(nano_choices::of(&nano, &user).await?.effort, None);

    Ok(())
}
