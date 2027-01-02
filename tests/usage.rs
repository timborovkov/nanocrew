use std::time::Duration;

use app::actions::nanos::{open_conversation, retire};
use app::actions::{nano_choices, runs, usage};
use app::ai::{NanoAgent, Reviewer};
use app::models::{ApprovalMode, ModelConnection, Nano, Provider, Purpose, Trigger, UsageRecord, User};
use app::services::prices;
use app::services::runner::Runner;
use app::services::sandbox::Sandbox;
use app::testing::owner;
use laravel::ai::{self, Agent, Reply, Usage};
use laravel::cache;
use laravel::http::client::{self, HttpFake};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};

const PRICES: &str = "https://models.test/*";

/// Reads the list of models, which most tests do without.
fn with_list() -> Application {
    app::testing::configure()
        .with_env("MODEL_LIST_URL", "https://models.test/api.json")
        .create()
}

async fn nano() -> laravel::Result<(User, Nano)> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;

    open_conversation(&nano).await?;

    Ok((user, nano))
}

async fn used(nano: &Nano, provider: Provider, model: &str, input: u64) -> laravel::Result<UsageRecord> {
    create!(UsageRecord {
        user_id: nano.creator_id,
        nano_id: nano.id,
        nano_name: nano.name.clone(),
        connection_id: None::<u64>,
        provider: Some(provider),
        model: model,
        asked_model: model,
        purpose: Purpose::Work,
        input_tokens: input,
        cached_tokens: 0_u64,
        cache_write_tokens: 0_u64,
        output_tokens: 0_u64,
        cost: None::<f64>,
        price_after: Some(Timestamp::from(laravel::now())),
    })
    .await
}

fn fake_prices() -> HttpFake {
    client::fake().with(
        PRICES,
        client::response().json(json!({
            "openai": { "models": {
                "gpt-x": { "cost": {
                    "input": 2.0, "output": 10.0, "cache_read": 0.5,
                    "tiers": [{ "input": 4.0, "output": 20.0, "tier": { "type": "context", "size": 200_000 } }],
                } },
                "odd": { "cost": null },
            } },
            "openrouter": { "models": { "maker/model": { "cost": { "input": 1.0, "output": 1.0 } } } },
        })),
    )
}

fn anthropic_says() -> String {
    [
        json!({ "type": "message_start", "message": { "id": "m", "type": "message", "role": "assistant", "content": [], "model": "claude-x", "usage": { "input_tokens": 12, "output_tokens": 0 } } }),
        json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "text", "text": "" } }),
        json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "text_delta", "text": "Hello." } }),
        json!({ "type": "content_block_stop", "index": 0 }),
        json!({ "type": "message_delta", "delta": { "stop_reason": "end_turn" }, "usage": { "output_tokens": 3 } }),
        json!({ "type": "message_stop" }),
    ]
    .iter()
    .map(|event| format!("event: {}\ndata: {event}\n\n", event["type"].as_str().unwrap_or_default()))
    .collect()
}

async fn send(nano: &Nano) -> laravel::Result<()> {
    runs::enqueue(nano, owner(nano).await?, Trigger::Message, "Hi").await?;

    let runner = laravel::resolve::<Runner>().await?;

    for _ in 0..6000 {
        if !runner.is_active(nano.id) {
            return Ok(());
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("the nano never finished");
}

/// Usage is written down next to the run, so it can come a moment later.
async fn written(count: usize) -> laravel::Result<Vec<UsageRecord>> {
    for _ in 0..6000 {
        let records = UsageRecord::query().order_by(UsageRecord::id.asc()).get().await?;

        if records.len() >= count {
            return Ok(records);
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    panic!("the usage never came");
}

async fn cost_of(record: &UsageRecord) -> laravel::Result<Option<f64>> {
    let record = UsageRecord::find_or_fail(record.id).await?;
    assert_eq!(record.price_after, None);

    Ok(record.cost)
}

#[laravel::test(app = with_list)]
async fn every_step_is_written_down(_app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let tokens = |input_tokens| Usage {
        input_tokens,
        output_tokens: 20,
        cache_read_input_tokens: Some(60),
        ..Usage::default()
    };
    let _fake = NanoAgent::fake().script([
        Reply::call("recall_memory", json!({ "query": "tea" })).with_usage(tokens(100)),
        Reply::text("Done.").with_usage(tokens(150)),
    ]);

    send(&nano).await?;

    let records = written(2).await?;

    assert_eq!(records.len(), 2);
    assert_eq!((records[0].user_id, records[0].nano_id), (user.id, Some(nano.id)));
    assert_eq!((records[0].input_tokens, records[1].input_tokens), (100, 150));
    assert_eq!((records[0].cached_tokens, records[0].output_tokens), (60, 20));
    assert_eq!(records[0].purpose, Purpose::Work);

    Ok(())
}

#[laravel::test(app = with_list)]
async fn an_answer_is_filed_under_its_connection(_app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let connection = connect(&user, Provider::Anthropic).await?;
    nano_choices::set_model(&nano, &user, Some((connection.id, "claude-x".to_owned()))).await?;
    let _http = client::fake().with("api.anthropic.com/v1/messages", anthropic_says());

    send(&nano).await?;

    let record = written(1).await?.remove(0);

    assert_eq!(record.connection_id, Some(connection.id));
    assert_eq!(
        (record.provider, record.model.as_str()),
        (Some(Provider::Anthropic), "claude-x")
    );
    assert_eq!((record.input_tokens, record.output_tokens), (12, 3));

    Ok(())
}

/// They know better than a list, which has the price of a model but not who ran it.
#[laravel::test(app = with_list)]
async fn a_cost_that_came_with_the_answer_counts(_app: Application) -> laravel::Result<()> {
    for (provider, model, usage, cost) in [
        (Provider::OpenRouter, "maker/model", json!({ "cost": 0.25 }), Some(0.25)),
        // With someone's own key at the company behind it...
        (
            Provider::OpenRouter,
            "maker/model",
            json!({ "cost": 0.25, "is_byok": true, "cost_details": { "upstream_inference_cost": 0.5 } }),
            Some(0.75),
        ),
        (Provider::OpenRouter, "maker/model", json!({ "cost": null }), None),
        (
            Provider::Xai,
            "grok-a",
            json!({ "cost_in_usd_ticks": 2_500_000_000_u64 }),
            Some(0.25),
        ),
    ] {
        let (user, nano) = nano().await?;
        let connection = connect(&user, provider).await?;
        nano_choices::set_model(&nano, &user, Some((connection.id, model.to_owned()))).await?;
        let mut counted = json!({
            "prompt_tokens": 12, "completion_tokens": 3, "input_tokens": 12, "output_tokens": 3,
        });
        for (name, value) in usage.as_object().expect("an object") {
            counted[name] = value.clone();
        }
        let says = if provider == Provider::Xai {
            let text = json!({ "type": "response.output_text.delta", "item_id": "m", "delta": "Hello." });
            let end = json!({ "type": "response.completed", "response": {
                "id": "r", "status": "completed", "model": model, "usage": counted,
            } });
            format!("data: {text}\n\ndata: {end}\n\n")
        } else {
            let text = json!({ "id": "c", "model": model, "choices": [
                { "index": 0, "delta": { "content": "Hello." }, "finish_reason": "stop" },
            ] });
            let end = json!({ "id": "c", "model": model, "choices": [], "usage": counted });
            format!("data: {text}\n\ndata: {end}\n\ndata: [DONE]\n\n")
        };
        let http = client::fake().with("*", says);

        send(&nano).await?;
        usage::settle().await;
        drop(http);

        let record = UsageRecord::query()
            .filter(UsageRecord::nano_id.eq(nano.id))
            .first_or_fail()
            .await?;
        assert_eq!(record.cost, cost, "{usage}");
        // Only then does the list have to say...
        assert_eq!(record.price_after.is_some(), cost.is_none(), "{usage}");
    }

    Ok(())
}

#[laravel::test(app = with_list)]
async fn checking_a_call_counts_too(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let (mut user, nano) = nano().await?;
    update!(user {
        approval_mode: ApprovalMode::Auto,
        approval_model_name: app::ai::chosen_model::server_model(),
    })
    .await?;
    let _fake = ai::fake()
        .script::<NanoAgent>([Reply::call("run_command", json!({ "command": "ls" }))])
        .script::<Reviewer>([Reply::text(r#"{"decision":"pass","reason":"Fine."}"#)])
        .script::<NanoAgent>([Reply::text("Done.")]);

    send(&nano).await?;

    let purposes = written(3).await?.into_iter().map(|record| record.purpose);

    assert_eq!(purposes.filter(|purpose| *purpose == Purpose::Check).count(), 1);

    Ok(())
}

#[laravel::test(app = with_list)]
async fn work_counts_once_for_the_nano_that_did_it(_app: Application) -> laravel::Result<()> {
    let (user, pip) = nano().await?;
    let scout = Nano::factory().of(&user).create().await?;
    open_conversation(&scout).await?;
    let took = |reply: Reply, input_tokens| {
        reply.with_usage(Usage {
            input_tokens,
            ..Usage::default()
        })
    };
    let starts = Reply::call("start_subagent", json!({ "name": "one", "task": "Do it" }));
    let asks = Reply::call("ask_nano", json!({ "id": scout.id, "request": "Look it up." }));
    let _fake = NanoAgent::fake()
        .script([took(starts, 1), took(Reply::text("It's on it."), 2)])
        // The subagent, Pip with its report, Scout, and Pip with Scout's answer...
        .script([took(Reply::text("Did it."), 3)])
        .script([took(asks, 4), took(Reply::text("Asked."), 5)])
        .script([took(Reply::text("Found it."), 6)])
        .script([took(Reply::text("Here it is."), 7)])
        .prevent_stray_prompts();

    send(&pip).await?;

    let mut used: Vec<_> = written(7)
        .await?
        .into_iter()
        .map(|record| (record.input_tokens, record.nano_id, record.purpose))
        .collect();
    used.sort_unstable_by_key(|(tokens, ..)| *tokens);
    let work = |tokens, nano: &Nano| (tokens, Some(nano.id), Purpose::Work);
    assert_eq!(
        used,
        [
            work(1, &pip),
            work(2, &pip),
            work(3, &pip),
            work(4, &pip),
            work(5, &pip),
            work(6, &scout),
            work(7, &pip)
        ]
    );

    Ok(())
}

#[laravel::test(app = with_list)]
async fn answers_get_the_price_of_the_day(_app: Application) -> laravel::Result<()> {
    let (_, nano) = nano().await?;
    let http = fake_prices();
    let cached = used(&nano, Provider::OpenAi, "gpt-x", 100_000).await?;
    UsageRecord::query()
        .filter(UsageRecord::id.eq(cached.id))
        .update()
        .cached_tokens(40_000)
        .output_tokens(10_000)
        .await?;
    let long = used(&nano, Provider::OpenAi, "gpt-x", 1_000_000).await?;
    let routed = used(&nano, Provider::OpenRouter, "maker/model:nitro", 1_000_000).await?;
    // Cheaper than the plain one, but nobody says how much...
    let batch = used(&nano, Provider::OpenRouter, "maker/model:batch", 1_000_000).await?;
    // The answer can leave out which variant it was...
    let unnamed = used(&nano, Provider::OpenRouter, "maker/model", 1_000_000).await?;
    UsageRecord::query()
        .filter(UsageRecord::id.eq(unnamed.id))
        .update()
        .asked_model("maker/model:batch")
        .await?;

    usage::price_new().await?;

    // 60k fresh, 40k cached and 10k out...
    let cost = cost_of(&cached).await?.expect("a cost");
    assert!((cost - 0.24).abs() < 1e-9, "{cost}");
    assert_eq!(cost_of(&long).await?, Some(4.0));
    assert_eq!(cost_of(&routed).await?, Some(1.0));
    assert_eq!(UsageRecord::find_or_fail(batch.id).await?.cost, None);
    assert_eq!(UsageRecord::find_or_fail(unnamed.id).await?.cost, None);

    used(&nano, Provider::OpenAi, "gpt-x", 1).await?;
    usage::price_new().await?;
    assert_eq!(http.sent().len(), 1, "the list is kept for a day");

    Ok(())
}

#[laravel::test(app = with_list)]
async fn a_model_can_answer_under_a_more_exact_name(_app: Application) -> laravel::Result<()> {
    let (_, nano) = nano().await?;
    let _http = fake_prices();
    let dated = used(&nano, Provider::OpenAi, "gpt-x-2026-10-01", 100_000).await?;
    let renamed = used(&nano, Provider::OpenAi, "something-else", 100_000).await?;
    UsageRecord::query()
        .filter(UsageRecord::id.eq(renamed.id))
        .update()
        .asked_model("gpt-x")
        .await?;

    usage::price_new().await?;

    assert_eq!(cost_of(&dated).await?, Some(0.2));
    assert_eq!(cost_of(&renamed).await?, Some(0.2));

    Ok(())
}

#[laravel::test(app = with_list)]
async fn a_model_too_new_for_the_list_gets_its_price_later(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano().await?;
    let record = used(&nano, Provider::OpenAi, "gpt-x", 1_000_000).await?;
    let unheard_of = used(&nano, Provider::OpenAi, "gpt-unheard-of", 1).await?;

    {
        let _http = client::fake().with(PRICES, json!({ "openai": { "models": {} } }));
        usage::price_new().await?;
        assert_eq!(UsageRecord::find_or_fail(record.id).await?.cost, None);
    }

    let _http = fake_prices();
    app.travel(25.hours());
    usage::price_new().await?;
    assert_eq!(cost_of(&record).await?, Some(4.0));

    // Nobody waits forever...
    app.travel(20.days());
    usage::price_new().await?;
    assert_eq!(cost_of(&unheard_of).await?, None);

    Ok(())
}

#[laravel::test(app = with_list)]
async fn an_answer_without_a_count_is_not_written_down(_app: Application) -> laravel::Result<()> {
    let (_, nano) = nano().await?;
    let _fake = NanoAgent::fake().script([
        Reply::call("recall_memory", json!({ "query": "tea" })).with_usage(Usage::default()),
        Reply::text("Done."),
    ]);

    send(&nano).await?;

    assert_eq!(written(1).await?.len(), 1);

    Ok(())
}

#[laravel::test(app = with_list)]
async fn prices_wait_until_the_list_can_be_reached(app: Application) -> laravel::Result<()> {
    let (_, nano) = nano().await?;
    let record = used(&nano, Provider::OpenAi, "gpt-x", 1_000_000).await?;

    {
        let http = client::fake().with(PRICES, client::response().status(500));

        usage::price_new().await?;
        usage::price_new().await?;

        assert_eq!(http.sent().len(), 1);
        assert!(UsageRecord::find_or_fail(record.id).await?.price_after.is_some());
    }

    let _http = fake_prices();
    app.travel(2.hours());
    usage::price_new().await?;

    assert_eq!(cost_of(&record).await?, Some(4.0));

    Ok(())
}

#[laravel::test(app = with_list)]
async fn the_page_adds_up_only_your_own_usage(app: Application) -> laravel::Result<()> {
    let (user, pip) = nano().await?;
    let other = Nano::factory().of(&user).create().await?;
    let (_, stranger) = nano().await?;
    let _http = fake_prices();

    app.travel(-40.days());
    used(&pip, Provider::OpenAi, "gpt-x", 7).await?;
    app.travel_back();

    used(&pip, Provider::OpenAi, "gpt-x", 1_000_000).await?;
    used(&other, Provider::ChatGpt, "gpt-x", 500_000).await?;
    used(&other, Provider::Compatible, "llama", 5).await?;
    used(&stranger, Provider::OpenAi, "gpt-x", 9).await?;
    usage::price_new().await?;

    let page = async |query: &str| {
        app.get(format!("/settings/usage{query}"))
            .acting_as(&user)
            .await
            .assert_inertia()
    };

    page("")
        .await
        .component("Settings/Usage")
        .equals("usage.totals.calls", 3)
        .equals("usage.totals.input_tokens", 1_500_005)
        .equals("usage.totals.cost", 4.0)
        // The plan isn't spending, but it says what it was worth...
        .equals("usage.totals.plan_value", 2.0)
        .equals("usage.totals.unpriced", 1)
        .equals("usage.models.0.model", "gpt-x")
        .equals("usage.models.0.on_plan", false)
        .equals("usage.models.1.on_plan", true)
        .equals("usage.nanos.0.id", pip.id)
        .equals("usage.nanos.0.models.0", "gpt-x")
        .has_count("usage.days", 1);
    page("?range=all")
        .await
        .equals("usage.totals.calls", 4)
        .has_count("usage.days", 2);
    page(&format!("?nano={}", other.id))
        .await
        .equals("usage.totals.calls", 2)
        // The other choices stay...
        .has_count("usage.nano_choices", 2);
    page("?model=OpenAI:gpt-x").await.equals("usage.totals.calls", 1);
    page(&format!("?nano={}", stranger.id))
        .await
        .equals("usage.totals.calls", 0);

    app.get(format!("/nanos/{}", pip.id))
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("nanoUsage.input_tokens", 1_000_000);

    Ok(())
}

#[laravel::test(app = with_list)]
async fn usage_outlives_the_nano(app: Application) -> laravel::Result<()> {
    let (user, mut nano) = nano().await?;
    used(&nano, Provider::OpenAi, "gpt-x", 10).await?;

    update!(nano { name: "Renamed" }).await?;
    retire(nano, &Sandbox::fake(), false, None).await?;

    app.get("/settings/usage")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("usage.nanos.0.name", "Renamed (deleted)")
        .equals("usage.totals.input_tokens", 10);

    Ok(())
}

async fn connect(user: &User, provider: Provider) -> laravel::Result<ModelConnection> {
    ModelConnection::factory()
        .for_(ModelConnection::user, user)
        .state(move |connection, _| connection.provider(provider))
        .create()
        .await
}

#[laravel::test(app = with_list)]
async fn openrouter_says_what_is_left_on_a_key(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let connection = connect(&user, Provider::OpenRouter).await?;
    connect(&User::factory().create().await?, Provider::OpenRouter).await?;

    let http = client::fake().with(
        "openrouter.ai/api/v1/key",
        json!({ "data": {
            "limit": 20.0, "limit_remaining": 12.5, "limit_reset": "monthly", "effective_budget": null,
            "usage_daily": 0.5, "usage_weekly": 3, "usage_monthly": 7.5,
        } }),
    );

    assert_eq!(
        serde_json::to_value(usage::allowances(user.id).await?)?,
        json!({ connection.id.to_string(): {
            "limit": { "total": 20.0, "left": 12.5, "resets": "monthly" },
            "spent_today": 0.5, "spent_this_week": 3.0, "spent_this_month": 7.5,
        } })
    );
    assert_eq!(http.sent().len(), 1);

    let body = app.get("/settings/usage").acting_as(&user).await.text();
    assert!(!body.contains("sk-ant-original"));

    Ok(())
}

#[laravel::test(app = with_list)]
async fn a_key_nobody_answers_for_has_no_allowance(_app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let connection = connect(&user, Provider::OpenRouter).await?;
    let _http = client::fake().with("openrouter.ai/api/v1/key", client::response().status(401));

    assert_eq!(usage::allowances(user.id).await?, [(connection.id, None)].into());

    Ok(())
}

#[laravel::test(app = with_list)]
async fn a_plan_shows_what_nanos_used_lately(app: Application) -> laravel::Result<()> {
    let (user, nano) = nano().await?;
    let plan = connect(&user, Provider::ChatGpt).await?;

    for (hours, tokens) in [(1, 1), (6, 10), (8 * 24, 100), (31 * 24, 1000)] {
        app.travel(-hours.hours());
        let record = used(&nano, Provider::ChatGpt, "gpt-x", tokens).await?;
        UsageRecord::query()
            .filter(UsageRecord::id.eq(record.id))
            .update()
            .connection_id(plan.id)
            .await?;
        app.travel_back();
    }

    app.get("/settings/models")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("plans.0.five_hours", 1)
        .equals("plans.0.week", 11)
        .equals("plans.0.month", 111);

    Ok(())
}

#[laravel::test(app = with_list)]
async fn a_list_that_was_slow_for_a_run_still_says_what_it_cost(_app: Application) -> laravel::Result<()> {
    let _list = fake_prices();
    let (_, nano) = nano().await?;
    let record = used(&nano, Provider::OpenAi, "gpt-x", 1_000_000).await?;
    cache::put("model-prices-slow", &true, 10.minutes()).await?;

    assert!(prices::load_soon().await?.is_none());
    usage::price_new().await?;

    assert!(UsageRecord::find_or_fail(record.id).await?.cost.is_some());
    // Runs have it from then on too...
    assert!(prices::load_soon().await?.is_some());

    Ok(())
}
