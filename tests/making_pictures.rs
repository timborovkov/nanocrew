//! Pictures that nanos make. No test sends anything to a real provider.

use app::actions::nanos::open_conversation;
use app::actions::{chats, coding, runs};
use app::ai::NanoAgent;
use app::models::{
    ApprovalMode, CodingAgent, CodingComputer, ModelConnection, Nano, Provider, Purpose, Room, Run, Trigger,
    UsageRecord, User,
};
use app::services::addresses::Address;
use app::services::image_models::{self, Wanted};
use app::services::providers::Access;
use app::services::sandbox::Sandbox;
use app::testing::{owner, settle};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use laravel::ai::{Agent, Reply};
use laravel::db::Json;
use laravel::http::client::{self, FakeResponse, HttpFake, Request};
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::{Value, json};

const OPENROUTER: &str = "https://openrouter.ai/api/v1/images";
const OPENAI: &str = "https://api.openai.com/v1/images/*";
const MODEL: &str = "maker/painter";

/// A PNG of this many pixels.
fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_pixel(width, height, image::Rgb([200, 40, 40]))
        .write_to(&mut bytes, image::ImageFormat::Png)
        .expect("a picture");

    bytes.into_inner()
}

/// Someone whose nano makes pictures with this model.
async fn artist(provider: Provider, model: &str) -> laravel::Result<(User, Nano, ModelConnection)> {
    let mut user = User::factory().create().await?;
    let user_id = user.id;
    let connection = ModelConnection::factory()
        .state(move |made, _| {
            let made = made.user_id(user_id).provider(provider);

            match provider {
                Provider::Compatible => made.address(Some("http://pictures.test/v1".to_owned())),
                _ => made,
            }
        })
        .create()
        .await?;
    let model = model.to_owned();
    update!(user {
        approval_mode: ApprovalMode::Never,
        picture_connection_id: Some(connection.id),
        picture_model_name: Some(model),
    })
    .await?;
    let nano = Nano::factory().of(&user).create().await?;
    open_conversation(&nano).await?;
    // So nothing asks for the list of prices...
    laravel::cache::put("model-prices-failed", &true, 1.hour()).await?;

    Ok((user, nano, connection))
}

fn draw(arguments: Value) -> Reply {
    Reply::call("make_picture", arguments)
}

/// Have the nano call these tools, and return what each answered.
async fn work(nano: &Nano, calls: Vec<Reply>) -> laravel::Result<Vec<Value>> {
    let _fake = NanoAgent::fake().script(calls.into_iter().chain([Reply::text("OK.")]));

    runs::enqueue(nano, owner(nano).await?, Trigger::Message, "Go").await?;
    settle(nano).await?;

    answers(nano).await
}

async fn answers(nano: &Nano) -> laravel::Result<Vec<Value>> {
    let chat = serde_json::to_value(chats::load(nano, owner(nano).await?).await?)?;

    Ok(chat["entries"]
        .as_array()
        .expect("entries")
        .iter()
        .filter(|entry| entry["kind"] == "used")
        .map(|entry| entry["output"]["value"].clone())
        .collect())
}

fn painted(cost: f64) -> FakeResponse {
    client::response().json(json!({
        "data": [{ "b64_json": BASE64.encode(png(40, 20)), "media_type": "image/png" }],
        "usage": { "prompt_tokens": 12, "completion_tokens": 1000, "cost": cost },
    }))
}

fn answering(url: &str, answer: FakeResponse) -> HttpFake {
    client::fake().with(url, answer).prevent_stray_requests()
}

/// What was written down for a picture.
async fn paid() -> laravel::Result<UsageRecord> {
    UsageRecord::query()
        .filter(UsageRecord::purpose.eq(Purpose::Draw))
        .first_or_fail()
        .await
}

fn body(request: &Request) -> Value {
    request.json().expect("JSON")
}

#[laravel::test]
async fn a_nano_makes_a_picture_and_its_owner_pays(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (user, nano, connection) = artist(Provider::OpenRouter, MODEL).await?;
    let http = answering(OPENROUTER, painted(0.04));

    let answer = work(&nano, vec![draw(json!({ "prompt": "A red fox", "shape": "wide" }))])
        .await?
        .pop()
        .expect("an answer");
    let path = answer["path"].as_str().expect("a path");
    assert!(path.starts_with("pictures/"), "{answer}");
    assert_eq!((&answer["width"], &answer["height"]), (&json!(40), &json!(20)));
    assert_eq!(answer["cost"], "$0.040");
    let saved = sandbox.read_file(&nano.sandbox, path, 1_000_000).await?;
    assert_eq!(image::load_from_memory(&saved).expect("a picture").width(), 40);

    let asked = body(&http.sent()[0]);
    assert_eq!(asked["model"], MODEL);
    assert_eq!(asked["prompt"], "A red fox");
    assert_eq!(asked["aspect_ratio"], "16:9");
    assert_eq!(asked["provider"]["data_collection"], "deny");

    let record = paid().await?;
    assert_eq!(
        (record.user_id, record.nano_id, record.connection_id, record.cost),
        (user.id, Some(nano.id), Some(connection.id), Some(0.04))
    );
    assert_eq!(Run::query().first_or_fail().await?.paid_pictures, 1);

    Ok(())
}

#[laravel::test]
async fn a_picture_is_changed_into_a_new_one(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (_, nano, _) = artist(Provider::OpenAi, "gpt-image-2.6-flare").await?;
    let original = png(30, 30);
    sandbox.write_file(&nano.sandbox, "uploads/cat.png", &original).await?;
    let http = answering(
        OPENAI,
        client::response().json(json!({
            "data": [{ "b64_json": BASE64.encode(png(40, 20)) }],
            "usage": {
                "input_tokens": 1000,
                "input_tokens_details": { "text_tokens": 0, "image_tokens": 1000 },
                "output_tokens": 1000,
            },
        })),
    );

    let answer = work(
        &nano,
        vec![draw(json!({ "prompt": "Add a hat", "picture": "uploads/cat.png" }))],
    )
    .await?
    .pop()
    .expect("an answer");
    assert!(answer["path"].is_string(), "{answer}");
    assert_eq!(
        sandbox.read_file(&nano.sandbox, "uploads/cat.png", 1_000_000).await?,
        original
    );

    let sent = http.sent();
    assert!(sent[0].url().ends_with("/images/edits"), "{}", sent[0].url());
    let asked = body(&sent[0]);
    let picture = asked["images"][0]["image_url"].as_str().expect("a picture");
    assert!(picture.starts_with("data:image/"), "{picture}");
    assert_eq!(asked["quality"], "medium");
    assert!(asked.get("size").is_none());

    // It only says how much went in and out...
    let cost = paid().await?.cost.expect("a cost");
    assert!((cost - 0.038).abs() < 1e-9, "{cost}");

    Ok(())
}

#[laravel::test]
async fn a_failed_picture_is_never_tried_again(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let (_, nano, _) = artist(Provider::OpenRouter, MODEL).await?;
    let http = answering(
        OPENROUTER,
        client::response()
            .status(503)
            .json(json!({ "error": { "message": "secret words" } })),
    );

    let answer = work(&nano, vec![draw(json!({ "prompt": "A red fox" }))]).await?[0].to_string();
    assert!(answer.contains("OpenRouter is having trouble"), "{answer}");
    assert!(answer.contains("may have cost something"), "{answer}");
    assert!(!answer.contains("secret words"), "{answer}");
    http.assert_sent_count(1);
    // Nobody knows what it cost, and it still took one of what the request gets...
    assert_eq!(paid().await?.cost, None);
    assert_eq!(Run::query().first_or_fail().await?.paid_pictures, 1);

    Ok(())
}

#[laravel::test]
async fn what_may_have_cost_something_goes_by_how_it_failed(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());

    for (status, says, records) in [(408, "took too long", 1), (401, "didn't accept the key", 0)] {
        let (user, nano, _) = artist(Provider::OpenRouter, MODEL).await?;
        let _http = answering(OPENROUTER, client::response().status(status).json(json!({})));

        let answer = work(&nano, vec![draw(json!({ "prompt": "A red fox" }))]).await?[0].to_string();
        assert!(answer.contains(says), "{answer}");
        assert_eq!(answer.contains("may have cost something"), records == 1, "{answer}");
        let written = UsageRecord::query()
            .filter(UsageRecord::user_id.eq(user.id))
            .filter(UsageRecord::purpose.eq(Purpose::Draw))
            .count()
            .await?;
        assert_eq!(written, records, "{status}");
    }

    Ok(())
}

#[laravel::test]
async fn a_request_that_never_left_cost_nothing(_app: Application) -> laravel::Result<()> {
    // Nobody listens there any more...
    let port = std::net::TcpListener::bind("127.0.0.1:0")?.local_addr()?.port();
    let access = Access {
        provider: Provider::Compatible,
        address: Some(Address::parse(&format!("http://127.0.0.1:{port}/v1"), true).expect("an address")),
        key: None,
        account: None,
    };
    let wanted = Wanted {
        prompt: "A red fox",
        shape: None,
        original: None,
    };

    let answer = image_models::make(&access, "flux", &wanted).await;
    assert!(
        answer
            .picture
            .is_err_and(|reason| reason.contains("couldn't be reached"))
    );
    assert!(!answer.charged);

    Ok(())
}

#[laravel::test]
async fn a_picture_that_cannot_be_saved_is_not_bought_again(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake());
    let (_, nano, _) = artist(Provider::OpenRouter, MODEL).await?;
    // So there can't be a folder of that name...
    sandbox.write_file(&nano.sandbox, "pictures", b"mine").await?;
    let _http = answering(OPENROUTER, painted(0.04));

    let answer = work(&nano, vec![draw(json!({ "prompt": "A red fox" }))]).await?[0].to_string();
    assert!(answer.contains("couldn't be saved"), "{answer}");
    assert!(answer.contains("Don't make it again"), "{answer}");
    assert_eq!(paid().await?.cost, Some(0.04));

    Ok(())
}

#[laravel::test]
async fn others_see_the_picture_but_not_what_it_cost(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let (mut user, nano, _) = artist(Provider::OpenRouter, MODEL).await?;
    let ben = User::factory().create().await?;
    app::testing::join(&ben, nano.space_id).await?;
    update!(user {
        spending_limit: Some(0.05)
    })
    .await?;

    {
        let _http = answering(OPENROUTER, painted(0.06));
        work(&nano, vec![draw(json!({ "prompt": "A red fox" }))]).await?;
    }
    let own = answers(&nano).await?;
    assert_eq!(own[0]["cost"], "$0.060");

    let chat = serde_json::to_value(chats::load(&nano, &ben).await?)?;
    let used = chat["entries"]
        .as_array()
        .expect("entries")
        .iter()
        .find(|entry| entry["kind"] == "used")
        .expect("a call");
    assert_eq!(used["output"]["value"]["path"], own[0]["path"]);
    assert!(!chat.to_string().contains("$0.060"), "{chat}");

    // Neither does the model that works for them...
    let http = client::fake().with("api.anthropic.com/*", client::response().status(400).json(json!({})));
    runs::enqueue(&nano, &ben, Trigger::Message, "What did you make?").await?;
    settle(&nano).await?;
    let sent = http.sent();
    let request = sent.last().expect("a request").data().to_string();
    assert!(request.contains("A red fox"), "{request}");
    assert!(!request.contains("$0.060"), "{request}");

    Ok(())
}

#[laravel::test]
async fn an_answer_without_a_picture_still_counts(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let (_, nano, _) = artist(Provider::OpenRouter, MODEL).await?;
    let http = answering(
        OPENROUTER,
        client::response().json(json!({ "data": [], "usage": { "cost": 0.03 } })),
    );

    let answer = work(&nano, vec![draw(json!({ "prompt": "A red fox" }))]).await?[0].to_string();
    assert!(answer.contains("sent back no picture"), "{answer}");
    http.assert_sent_count(1);
    assert_eq!(paid().await?.cost, Some(0.03));

    Ok(())
}

#[laravel::test]
async fn one_request_gets_ten_pictures_over_all_its_nanos(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let (_, nano, _) = artist(Provider::OpenRouter, MODEL).await?;
    let http = answering(OPENROUTER, painted(0.01));

    // Another nano already made nine for the same request...
    let _fake = NanoAgent::fake().script([Reply::text("OK.")]).script(
        (0..3)
            .map(|n| draw(json!({ "prompt": format!("Fox {n}") })))
            .chain([Reply::text("OK.")]),
    );
    runs::enqueue(&nano, owner(&nano).await?, Trigger::Message, "Go").await?;
    settle(&nano).await?;
    let first = Run::query().first_or_fail().await?;
    Run::query().update().paid_pictures(9).await?;
    runs::add(
        &nano,
        owner(&nano).await?,
        Trigger::Message,
        "Go on",
        runs::Place {
            chain: first.chain.clone(),
            ..runs::Place::in_room(Room::MAIN)
        },
    )
    .await?;
    runs::start(&nano).await?;
    settle(&nano).await?;

    http.assert_sent_count(1);
    let answers = answers(&nano).await?;
    assert!(answers[0]["path"].is_string(), "{answers:?}");
    assert!(answers[1].to_string().contains("All 10 pictures"), "{answers:?}");

    Ok(())
}

#[laravel::test]
async fn a_reached_limit_stops_a_picture_before_it_is_paid_for(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let (mut user, nano, _) = artist(Provider::OpenRouter, MODEL).await?;
    update!(user {
        spending_limit: Some(0.05)
    })
    .await?;
    let http = answering(OPENROUTER, painted(0.06));

    // Faked, the nano's own model costs nothing, so only the first picture counts...
    let answers = work(
        &nano,
        vec![
            draw(json!({ "prompt": "A red fox" })),
            draw(json!({ "prompt": "Another" })),
        ],
    )
    .await?;

    http.assert_sent_count(1);
    assert!(answers[0]["path"].is_string(), "{answers:?}");
    assert!(
        answers.get(1).is_none_or(|answer| answer["path"].is_null()),
        "{answers:?}"
    );

    Ok(())
}

#[laravel::test]
async fn nobody_makes_pictures_until_they_pick_a_model(app: Application) -> laravel::Result<()> {
    let _sandbox = app.swap(Sandbox::fake());
    let (mut user, nano, connection) = artist(Provider::OpenRouter, MODEL).await?;
    let http = answering(OPENROUTER, painted(0.01));
    let picked = json!({ "connection_id": connection.id, "model": MODEL });

    app.put("/settings/picture-model")
        .acting_as(&user)
        .json(json!({ "connection_id": null, "model": null }))
        .await
        .assert_redirect();
    let answers = work(&nano, vec![draw(json!({ "prompt": "A red fox" }))]).await?;
    assert!(answers.iter().all(|answer| answer["path"].is_null()), "{answers:?}");
    http.assert_nothing_sent();

    let stranger = User::factory().create().await?;
    app.put("/settings/picture-model")
        .acting_as(&stranger)
        .json(picked.clone())
        .await
        .assert_not_found();
    user = User::find_or_fail(user.id).await?;
    assert_eq!(user.picture_model_name, None);
    app.put("/settings/picture-model")
        .acting_as(&user)
        .json(picked)
        .await
        .assert_redirect();
    user = User::find_or_fail(user.id).await?;
    app.get("/settings/models")
        .acting_as(&user)
        .await
        .assert_inertia()
        .equals("pictureModel.name", MODEL)
        .equals("pictureModel.connection_id", connection.id);

    // When the connection goes, its owner hears that, and no other model takes over...
    app.delete(format!("/settings/models/{}", connection.id))
        .acting_as(&user)
        .await
        .assert_redirect();
    user = User::find_or_fail(user.id).await?;
    assert_eq!(user.picture_connection_id, None);
    assert_eq!(user.picture_model_name.as_deref(), Some(MODEL));

    Ok(())
}

#[laravel::test]
async fn only_models_whose_cost_is_known_can_be_picked(app: Application) -> laravel::Result<()> {
    for (provider, model, fine) in [
        (Provider::OpenAi, "gpt-image-2.6-flare", true),
        (Provider::OpenAi, "gpt-image-9", false),
        (Provider::Gemini, "gemini-9-image", false),
        (Provider::OpenRouter, "maker/painter:free", false),
        (Provider::ChatGpt, "gpt-image-2", true),
        (Provider::ChatGpt, "gpt-image-2.6-flare", false),
        (Provider::Anthropic, "claude-a", false),
        (Provider::Compatible, "flux", true),
    ] {
        let (user, _, connection) = artist(provider, "none").await?;
        let answer = app
            .put("/settings/picture-model")
            .acting_as(&user)
            .json(json!({ "connection_id": connection.id, "model": model }))
            .await;

        if fine {
            answer.assert_redirect();
        } else {
            answer.assert_invalid(&["model"]);
        }
    }

    Ok(())
}

async fn sign_in_to_codex(sandbox: &Sandbox, user: &User) -> laravel::Result<String> {
    let computer = coding::computer_for(user, &app::testing::login()).await?;
    sandbox.start(&computer.sandbox).await?;
    CodingComputer::query()
        .filter(CodingComputer::id.eq(computer.id))
        .update()
        .agents(Json(vec![CodingAgent::Codex]))
        .await?;

    Ok(computer.sandbox)
}

async fn need(app: &Application, user: &User) -> Value {
    let page = app.get("/settings/models").acting_as(user).await;

    page.assert_inertia().page().props["pictureModel"]["need"].clone()
}

#[laravel::test]
async fn a_chatgpt_plan_has_codex_make_the_picture(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano, connection) = artist(Provider::ChatGpt, "gpt-image-2").await?;
    let http = client::fake().prevent_stray_requests();
    sandbox.paint(&png(40, 20));
    sandbox.answer_commands("made\n");

    // Without a sign-in nothing is tried...
    assert_eq!(need(&app, &user).await, "sign_in");
    let answers = work(&nano, vec![draw(json!({ "prompt": "A red fox" }))]).await?;
    assert!(answers.iter().all(|answer| answer["path"].is_null()), "{answers:?}");
    assert_eq!(
        UsageRecord::query()
            .filter(UsageRecord::purpose.eq(Purpose::Draw))
            .count()
            .await?,
        0
    );

    let computer = sign_in_to_codex(&sandbox, &user).await?;
    assert_eq!(need(&app, &user).await, Value::Null);
    let answer = work(&nano, vec![draw(json!({ "prompt": "A red fox", "shape": "tall" }))])
        .await?
        .pop()
        .expect("an answer");
    let path = answer["path"].as_str().expect("a path").to_owned();
    assert_eq!((&answer["width"], &answer["height"]), (&json!(40), &json!(20)));

    // The next one changes it, and what it was made from doesn't stay on that computer...
    let changed = work(&nano, vec![draw(json!({ "prompt": "Make it blue", "picture": path }))])
        .await?
        .pop()
        .expect("an answer");
    assert!(changed["path"].is_string(), "{changed}");
    let asked: Vec<String> = sandbox
        .commands()
        .into_iter()
        .filter(|command| command.contains("$imagegen"))
        .collect();
    assert!(
        asked[0].contains("A red fox") && asked[0].contains("9:16"),
        "{}",
        asked[0]
    );
    assert!(
        asked[1].contains("Make it blue") && asked[1].contains("original."),
        "{}",
        asked[1]
    );

    for command in &asked {
        let id = command.split('\'').nth(1).expect("an ID");
        for file in ["picture", "original.png", "original.jpg"] {
            let left = sandbox
                .read_file(&computer, &format!("pictures/{id}/{file}"), 1_000_000)
                .await;
            assert!(left.is_err(), "{file}");
        }
    }

    let record = paid().await?;
    assert_eq!(
        (record.user_id, record.connection_id, record.provider, record.cost),
        (user.id, Some(connection.id), Some(Provider::ChatGpt), None)
    );
    http.assert_nothing_sent();

    Ok(())
}

#[laravel::test]
async fn a_plan_that_makes_none_says_what_to_do(app: Application) -> laravel::Result<()> {
    let sandbox = app.swap(Sandbox::fake_with_browser());
    let (user, nano, _) = artist(Provider::ChatGpt, "gpt-image-2").await?;
    sign_in_to_codex(&sandbox, &user).await?;

    // Whatever else it prints never gets to the chat...
    for (printed, said) in [
        ("limit", "limit of their ChatGPT plan"),
        ("sk-secret", "made no picture"),
        ("too_slow", "took too long"),
        ("never_began", "npm install --global @openai/codex"),
        ("signed_out", "isn't signed in"),
    ] {
        sandbox.answer_commands(printed);
        let answers = work(&nano, vec![draw(json!({ "prompt": "A red fox" }))]).await?;
        let last = answers.last().expect("an answer").to_string();
        assert!(last.contains(said) && !last.contains("sk-secret"), "{last}");
    }

    // It has to be done again first, and the page says so...
    assert_eq!(need(&app, &user).await, "sign_in");

    Ok(())
}
