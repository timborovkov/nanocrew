//! Speaking to nanos. No test sends anything to a real provider.

use app::actions::{models, usage, voice};
use app::models::{ListedModel, Listens, ModelConnection, Provider, Purpose, UsageRecord, User};
use laravel::http::client::{self, Attachment, FakeResponse, HttpFake, Request};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;

const OPENROUTER: &str = "https://openrouter.ai/api/v1/audio/transcriptions";
const OPENROUTER_ID: &str = "OpenRouter/openai/gpt-transcribe";

/// The start of what Chrome records.
const WEBM: &[u8] = &[
    0x1a, 0x45, 0xdf, 0xa3, 0x9f, 0x42, 0x86, 0x81, 0x01, 0x42, 0xf7, 0x81, 1, 2, 3,
];
/// The start of what Safari records.
const MP4: &[u8] = b"\0\0\0\x1cftypiso5\0\0\x02\0iso5iso6mp41rest";

fn app(settings: &[(&'static str, &'static str)]) -> Application {
    app::testing::configure()
        .with_envs([
            ("SHARE_SERVER_MODEL", "false"),
            ("ANTHROPIC_API_KEY", ""),
            ("GEMINI_API_KEY", ""),
            ("OPENAI_API_KEY", ""),
            ("XAI_API_KEY", ""),
        ])
        .with_envs(settings.iter().copied())
        .create()
}

fn without_keys() -> Application {
    app(&[])
}

fn with_a_server_key() -> Application {
    app(&[
        ("OPENAI_API_KEY", "sk-server"),
        ("OPENAI_BASE_URL", "https://openai.test/v1"),
    ])
}

fn with_a_shared_server_key() -> Application {
    app(&[
        ("OPENAI_API_KEY", "sk-server"),
        ("OPENAI_BASE_URL", "https://openai.test/v1"),
        ("SHARE_SERVER_MODEL", "true"),
    ])
}

async fn connect(user: &User, provider: Provider) -> laravel::Result<ModelConnection> {
    let user_id = user.id;

    ModelConnection::factory()
        .state(move |made, _| made.user_id(user_id).provider(provider))
        .create()
        .await
}

/// Someone with one connection.
async fn someone_with(provider: Provider) -> laravel::Result<(User, ModelConnection)> {
    let user = User::factory().create().await?;
    let connection = connect(&user, provider).await?;

    Ok((user, connection))
}

async fn say(app: &Application, user: &User, sound: &[u8], told: Option<&str>) -> TestResponse {
    let form = [("seconds", Some("12")), ("told", told)];
    let form: Vec<_> = form
        .into_iter()
        .filter_map(|(name, value)| Some((name, value?)))
        .collect();

    app.post("/dictation")
        .acting_as(user)
        .form(form)
        .attach("sound", Attachment::from_data(sound.to_vec(), "sound.bin"))
        .await
}

fn hears(place: &str, answer: Value) -> HttpFake {
    client::fake().with(place, answer).prevent_stray_requests()
}

fn body(request: &Request) -> Value {
    request.json().expect("JSON")
}

#[laravel::test(app = without_keys)]
async fn openrouter_listens_without_any_settings(app: Application) -> laravel::Result<()> {
    let (user, connection) = someone_with(Provider::OpenRouter).await?;
    let http = hears(
        OPENROUTER,
        json!({ "text": " Guten Morgen, buy oat milk. ", "usage": { "seconds": 9.2, "cost": 0.00069 } }),
    );

    let card = voice::card(&user).await?;
    let listener = card.listener.expect("a listener");
    assert_eq!(
        (listener.id.as_str(), listener.model.as_str()),
        (OPENROUTER_ID, "openai/gpt-transcribe")
    );
    assert!(!card.told && !card.sends_at_once);

    let response = say(&app, &user, WEBM, Some(OPENROUTER_ID)).await;
    response.assert_ok();
    assert_eq!(response.json()["text"], "Guten Morgen, buy oat milk.");

    let request = http.sent().remove(0);
    assert_eq!(request.header("authorization"), Some("Bearer sk-ant-original-key-1234"));
    assert_eq!(
        body(&request),
        json!({
            "model": "openai/gpt-transcribe",
            "input_audio": { "data": "GkXfo59ChoEBQveBAQID", "format": "webm" },
            // Nobody who trains on it...
            "provider": { "data_collection": "deny" },
        })
    );

    let used = UsageRecord::query().first_or_fail().await?;
    assert_eq!(
        (used.user_id, used.nano_id, used.connection_id),
        (user.id, None, Some(connection.id))
    );
    assert_eq!(
        (used.purpose, used.seconds, used.cost),
        (Purpose::Listen, Some(10), Some(0.00069))
    );
    assert_eq!(used.price_after, None);

    Ok(())
}

#[laravel::test(app = without_keys)]
async fn nothing_is_sent_before_they_know_where_it_goes(app: Application) -> laravel::Result<()> {
    let (user, _) = someone_with(Provider::OpenRouter).await?;
    let http = hears(OPENROUTER, json!({ "text": "Hello" }));

    for told in [None, Some("OpenAI/gpt-transcribe")] {
        say(&app, &user, WEBM, told).await.assert_status(409);
    }

    assert!(http.sent().is_empty());

    say(&app, &user, WEBM, Some(OPENROUTER_ID)).await.assert_ok();
    // From then on they know...
    say(&app, &user, WEBM, None).await.assert_ok();

    // Until it goes somewhere else.
    connect(&user, Provider::OpenAi).await?;
    say(&app, &user, WEBM, None).await.assert_status(409);
    assert_eq!(http.sent().len(), 2);

    Ok(())
}

#[laravel::test(app = without_keys)]
async fn each_provider_gets_the_sound_its_own_way(app: Application) -> laravel::Result<()> {
    let answers = json!({
        "text": "Hello",
        "steps": [{ "type": "thought" }, { "type": "model_output", "content": [{ "type": "text", "text": "Hello" }] }],
    });

    for (provider, place, key) in [
        (
            Provider::OpenAi,
            "https://api.openai.com/v1/audio/transcriptions",
            "authorization",
        ),
        (Provider::Xai, "https://api.x.ai/v1/stt", "authorization"),
        (
            Provider::Gemini,
            "https://generativelanguage.googleapis.com/v1beta/interactions",
            "x-goog-api-key",
        ),
    ] {
        let (user, _) = someone_with(provider).await?;
        let listener = voice::card(&user).await?.listener.expect("a listener");
        let http = hears(place, answers.clone());

        let response = say(&app, &user, MP4, Some(&listener.id)).await;
        response.assert_ok();
        assert_eq!(response.json()["text"], "Hello");

        let request = http.sent().remove(0);
        assert!(
            request
                .header(key)
                .is_some_and(|value| value.contains("original-key-1234"))
        );

        if provider == Provider::Gemini {
            let sent = body(&request);
            assert_eq!(sent["store"], false);
            assert_eq!(sent["input"][0]["mime_type"], "audio/m4a");
        } else {
            assert!(request.has_file("file", "speech.m4a"));
        }
    }

    let costs: Vec<_> = UsageRecord::query()
        .order_by(UsageRecord::id.asc())
        .get()
        .await?
        .into_iter()
        .map(|used| used.cost)
        .collect();
    let near = |cost: Option<f64>, wanted: f64| cost.is_some_and(|cost| (cost - wanted).abs() < 1e-9);

    // Twelve seconds, by the clock of whoever spoke...
    assert!(near(costs[0], 0.0009), "{costs:?}");
    assert!(near(costs[1], 12.0 * 0.1 / 3600.0), "{costs:?}");
    assert_eq!(costs[2], None, "Gemini charges for tokens");

    Ok(())
}

#[laravel::test(app = without_keys)]
async fn silence_is_not_a_message(app: Application) -> laravel::Result<()> {
    let (user, _) = someone_with(Provider::OpenRouter).await?;

    for text in ["", " .", "…\u{7}"] {
        let _http = hears(OPENROUTER, json!({ "text": text }));
        let response = say(&app, &user, WEBM, Some(OPENROUTER_ID)).await;

        response.assert_ok();
        assert_eq!(response.json()["text"], "");
    }

    Ok(())
}

#[laravel::test(app = without_keys)]
async fn a_provider_can_not_do_harm_with_its_answer(app: Application) -> laravel::Result<()> {
    let (user, _) = someone_with(Provider::OpenRouter).await?;
    let secret = "sk-ant-original-key-1234 heard: my secret";
    let refuses = |status| client::response().status(status).json(json!({ "error": secret }));
    let says = |words: usize| client::response().json(json!({ "text": "word ".repeat(words) }));
    let answers: [(FakeResponse, &str); 8] = [
        (refuses(401), "didn't accept the key"),
        (refuses(402), "no credit left"),
        (refuses(404), "may train on your voice"),
        (refuses(429), "limiting"),
        (refuses(500), "having trouble"),
        (client::response().body(secret), "something unexpected"),
        (says(5_000), "more than fits"),
        (says(300_000), "too much"),
    ];

    for (answer, reason) in answers {
        let http = client::fake().with(OPENROUTER, answer).prevent_stray_requests();
        let response = say(&app, &user, WEBM, Some(OPENROUTER_ID)).await;
        response.assert_status(502);
        let message = response.json()["message"].to_string();

        assert!(message.contains(reason), "{message}");
        assert!(!message.contains("secret") && !message.contains("1234"), "{message}");
        assert_eq!(http.sent().len(), 1, "it was asked twice");
    }

    assert_eq!(UsageRecord::query().count().await?, 0);

    Ok(())
}

#[laravel::test(app = without_keys)]
async fn only_a_recording_is_sent_on(app: Application) -> laravel::Result<()> {
    let (user, _) = someone_with(Provider::OpenRouter).await?;
    let http = hears(OPENROUTER, json!({ "text": "Hello" }));

    for sound in [&b"%PDF-1.7 and more"[..], b"tiny", b""] {
        say(&app, &user, sound, Some(OPENROUTER_ID)).await.assert_status(302);
    }

    assert!(http.sent().is_empty());

    Ok(())
}

#[laravel::test(app = with_a_server_key)]
async fn the_servers_key_only_listens_to_whoever_pays_for_it(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let other = User::factory().create().await?;
    let http = hears(
        "https://openai.test/v1/audio/transcriptions",
        json!({ "text": "Hello" }),
    );

    assert!(voice::card(&other).await?.listener.is_none());
    say(&app, &other, WEBM, Some("OpenAI/gpt-transcribe"))
        .await
        .assert_status(409);
    assert!(http.sent().is_empty());

    say(&app, &owner, WEBM, Some("OpenAI/gpt-transcribe")).await.assert_ok();
    assert_eq!(http.sent()[0].header("authorization"), Some("Bearer sk-server"));

    Ok(())
}

#[laravel::test(app = with_a_shared_server_key)]
async fn the_servers_key_can_be_shared(_app: Application) -> laravel::Result<()> {
    User::factory().create().await?;
    let other = User::factory().create().await?;

    assert!(voice::card(&other).await?.listener.is_some());

    Ok(())
}

#[laravel::test(app = without_keys)]
async fn someone_picks_who_listens(app: Application) -> laravel::Result<()> {
    let (user, openrouter) = someone_with(Provider::OpenRouter).await?;
    let anthropic = connect(&user, Provider::Anthropic).await?;
    let stranger = User::factory().create().await?;
    let pick = async |user: &User, connection: &ModelConnection, model: &str| {
        app.put("/settings/voice/model")
            .acting_as(user)
            .json(json!({ "connection_id": connection.id, "model": model }))
            .await
    };

    pick(&stranger, &openrouter, "openai/gpt-transcribe")
        .await
        .assert_not_found();
    pick(&user, &anthropic, "claude-x").await.assert_invalid(&["model"]);
    // Whoever offers it for nothing may keep what it hears...
    pick(&user, &openrouter, "fish-audio/transcribe-2-pro:free")
        .await
        .assert_invalid(&["model"]);

    pick(&user, &openrouter, "mistralai/voxtral-mini-transcribe-3-1")
        .await
        .assert_redirect();
    let card = voice::card(&user).await?;
    assert!(card.told, "the page they picked it on says where it goes");
    assert_eq!(
        card.listener.map(|listener| (listener.model, listener.picked)),
        Some(("mistralai/voxtral-mini-transcribe-3-1".to_owned(), true))
    );

    for change in [json!({ "sends_at_once": true }), json!({ "listens": "off" })] {
        app.patch("/settings/voice")
            .acting_as(&user)
            .json(change)
            .await
            .assert_redirect();
    }

    let card = voice::card(&user).await?;
    assert_eq!((card.listens, card.sends_at_once), (Listens::Off, true));
    assert!(card.listener.is_none());
    say(&app, &user, WEBM, Some(OPENROUTER_ID)).await.assert_status(409);

    Ok(())
}

#[laravel::test(app = without_keys)]
async fn nobody_else_listens_when_a_pick_is_gone(app: Application) -> laravel::Result<()> {
    let (user, picked) = someone_with(Provider::OpenRouter).await?;
    connect(&user, Provider::OpenAi).await?;
    voice::pick(&user, Some((picked.id, "openai/whisper-large-v3".to_owned()))).await?;

    // Turning it off and on again keeps the pick...
    voice::listen_with(&user, Listens::Off).await?;
    voice::listen_with(&user, Listens::Model).await?;
    let card = voice::card(&user).await?;
    assert_eq!(
        card.listener.map(|listener| listener.model).as_deref(),
        Some("openai/whisper-large-v3")
    );

    models::remove(picked).await?;

    let card = voice::card(&user).await?;
    assert!(card.listener.is_none());
    assert_eq!(card.gone.as_deref(), Some("openai/whisper-large-v3"));

    let response = say(&app, &user, WEBM, Some("OpenAI/gpt-transcribe")).await;
    response.assert_status(409);
    assert!(response.json()["message"].to_string().contains("is gone"));

    // Until they choose again.
    voice::pick(&user, None).await?;
    let card = voice::card(&user).await?;
    assert_eq!(card.gone, None);
    assert_eq!(card.listener.map(|listener| listener.provider), Some(Provider::OpenAi));

    Ok(())
}

#[laravel::test(app = without_keys)]
async fn openrouter_says_which_models_can_listen(_app: Application) -> laravel::Result<()> {
    let (user, _) = someone_with(Provider::OpenRouter).await?;
    let model = |id: &str, makes: &str| json!({ "id": id, "name": format!("Name of {id}"), "architecture": { "output_modalities": [makes] } });
    let list = json!({ "data": [
        model("mistralai/voxtral", "transcription"),
        model("mistralai/voxtral:batch", "transcription"),
        model("fish/transcribe:free", "transcription"),
        model("maker/chat", "text"),
    ] });

    {
        let _http = hears("https://openrouter.ai/api/v1/models*", list);
        let groups = voice::groups(user.id).await?;
        let ids: Vec<_> = groups[0].models.iter().map(|model| model.id.as_str()).collect();
        assert_eq!(ids, ["mistralai/voxtral"]);
    }

    // Without an answer there's still the usual one...
    let _http = client::fake().with("*", 500);
    let groups = voice::groups(user.id).await?;
    assert_eq!(
        groups[0].models,
        [ListedModel {
            id: "openai/gpt-transcribe".to_owned(),
            name: "GPT Transcribe".to_owned()
        }]
    );

    Ok(())
}

#[laravel::test(app = without_keys)]
async fn only_our_own_pages_may_use_the_microphone(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/settings/voice")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_header("permissions-policy", "microphone=(self), camera=()");
    app.get("/p/nothing-here")
        .await
        .assert_header("permissions-policy", "microphone=(), camera=()");

    Ok(())
}

#[laravel::test(app = without_keys)]
async fn dictating_shows_up_in_what_was_used(app: Application) -> laravel::Result<()> {
    let (user, _) = someone_with(Provider::OpenRouter).await?;
    let _http = hears(
        OPENROUTER,
        json!({ "text": "Hello", "usage": { "seconds": 60, "cost": 0.0045 } }),
    );
    say(&app, &user, WEBM, Some(OPENROUTER_ID)).await.assert_ok();

    let report = usage::report(&user, usage::Selection::default()).await?;

    assert_eq!((report.nanos[0].id, report.nanos[0].name.as_str()), (None, "Dictation"));
    assert_eq!((report.totals.seconds, report.totals.unpriced), (60, 0));
    assert!(report.nano_choices.is_empty());

    Ok(())
}
