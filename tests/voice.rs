//! Speaking to nanos. No test sends anything to a real provider.

use std::time::Duration;

use app::actions::{models, usage, voice};
use app::models::{ListedModel, Listens, ModelConnection, Provider, Purpose, UsageRecord, User};
use app::services::voice::listen::Sound;
use app::services::voice::{Part, Turns};
use laravel::db;
use laravel::http::client::{self, Attachment, FakeResponse, HttpFake, Request};
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio::time::timeout;

const OPENROUTER: &str = "https://openrouter.ai/api/v1/audio/transcriptions";
const OPENROUTER_ID: &str = "1/OpenRouter/openai/gpt-transcribe";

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

fn with_the_servers_openai_key() -> Application {
    app(&[("OPENAI_API_KEY", "sk-server")])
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

/// A server of someone's own on this computer. It answers everything with `answer`, once `open` says so,
/// and says which paths it was asked for.
struct Own {
    address: String,
    asked: watch::Receiver<Vec<String>>,
    open: watch::Sender<bool>,
}

async fn own_server(answer: &'static str) -> laravel::Result<Own> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let address = format!("http://{}/v1", listener.local_addr()?);
    let (ask, asked) = watch::channel(Vec::new());
    let (open, _) = watch::channel(true);
    let gate = open.clone();

    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let (ask, mut gate) = (ask.clone(), gate.subscribe());

            tokio::spawn(async move {
                let mut request = Vec::new();

                // Its last part ends with the boundary and two dashes...
                while !request.ends_with(b"--\r\n") && stream.read_buf(&mut request).await.unwrap_or_default() > 0 {}

                let line = String::from_utf8_lossy(&request);
                let path = line.split(' ').nth(1).unwrap_or_default().to_owned();
                ask.send_modify(|asked| asked.push(path));

                let _ = gate.wait_for(|open| *open).await;
                let _ = stream.write_all(answer.as_bytes()).await;
            });
        }
    });

    Ok(Own { address, asked, open })
}

const HELLO: &str = "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 16\r\nconnection: close\r\n\r\n{\"text\":\"Hello\"}";

/// Someone whose own server listens.
async fn listening_at(user: &User, address: &str) -> laravel::Result<String> {
    let connection = create!(ModelConnection {
        user: user,
        provider: Provider::Compatible,
        address: address,
        models: Vec::new(),
        checked: false,
        version: "1",
    })
    .await?;
    voice::pick(
        user,
        &app::testing::login(),
        Some((connection.id, "whisper".to_owned())),
    )
    .await?;

    Ok(voice::card(user).await?.listener.expect("a listener").id)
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

    for told in [None, Some("server/openai.test/gpt-transcribe")] {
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
    let answers: [(FakeResponse, &str, bool); 8] = [
        (refuses(402), "no credit left", true),
        (refuses(404), "may train on your voice", true),
        (refuses(429), "limiting", false),
        (refuses(500), "having trouble", false),
        (client::response().body(secret), "something unexpected", false),
        (says(5_000), "more than fits", false),
        (says(300_000), "too much", false),
        // Nothing asks with it after that...
        (refuses(401), "didn't accept the key", true),
    ];

    for (answer, reason, in_settings) in answers {
        let http = client::fake().with(OPENROUTER, answer).prevent_stray_requests();
        let response = say(&app, &user, WEBM, Some(OPENROUTER_ID)).await;
        response.assert_status(502);
        let message = response.json()["message"].to_string();

        assert!(message.contains(reason), "{message}");
        assert!(!message.contains("secret") && !message.contains("1234"), "{message}");
        assert_eq!(response.json()["in_settings"], in_settings, "{message}");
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
    say(&app, &other, WEBM, Some("server/openai.test/gpt-transcribe"))
        .await
        .assert_status(409);
    assert!(http.sent().is_empty());

    say(&app, &owner, WEBM, Some("server/openai.test/gpt-transcribe"))
        .await
        .assert_ok();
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
    voice::pick(
        &user,
        &app::testing::login(),
        Some((picked.id, "openai/whisper-large-v3".to_owned())),
    )
    .await?;

    // Turning it off and on again keeps the pick...
    voice::listen_with(&user, &app::testing::login(), Listens::Off).await?;
    voice::listen_with(&user, &app::testing::login(), Listens::Model).await?;
    let card = voice::card(&user).await?;
    assert_eq!(
        card.listener.map(|listener| listener.model).as_deref(),
        Some("openai/whisper-large-v3")
    );

    models::remove(picked).await?;

    let card = voice::card(&user).await?;
    assert!(card.listener.is_none());
    assert_eq!(card.gone.as_deref(), Some("openai/whisper-large-v3"));

    let response = say(&app, &user, WEBM, Some("server/openai.test/gpt-transcribe")).await;
    response.assert_status(409);
    assert!(response.json()["message"].to_string().contains("is gone"));

    // Until they choose again.
    voice::pick(&user, &app::testing::login(), None).await?;
    let card = voice::card(&user).await?;
    assert_eq!(card.gone, None);
    assert_eq!(
        card.listener.map(|listener| listener.provider),
        Some(Some(Provider::OpenAi))
    );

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
        let groups = voice::groups(Part::Listen, user.id).await?;
        let ids: Vec<_> = groups[0].models.iter().map(|model| model.id.as_str()).collect();
        assert_eq!(ids, ["mistralai/voxtral"]);
    }

    // Without an answer there's still the usual one...
    let _http = client::fake().with("*", 500);
    let groups = voice::groups(Part::Listen, user.id).await?;
    assert_eq!(
        groups[0].models,
        [ListedModel {
            id: "openai/gpt-transcribe".to_owned(),
            name: "GPT Transcribe".to_owned(),
            ..ListedModel::default()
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

#[laravel::test(app = with_a_server_key)]
async fn a_key_for_somewhere_else_says_where(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let _http = hears(
        "https://openai.test/v1/audio/transcriptions",
        json!({ "text": "Hello" }),
    );

    let listener = voice::card(&user).await?.listener.expect("a listener");
    assert_eq!(listener.label, "openai.test");
    assert!(listener.id.contains("openai.test"), "{}", listener.id);

    say(&app, &user, WEBM, Some(&listener.id)).await.assert_ok();
    let used = UsageRecord::query().first_or_fail().await?;
    assert_eq!(used.cost, None, "nobody knows what they charge there");

    Ok(())
}

#[laravel::test(app = with_the_servers_openai_key)]
async fn another_key_at_the_same_provider_is_somewhere_else(_app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let id = async || {
        voice::card(&user)
            .await
            .map(|card| card.listener.expect("a listener").id)
    };

    let of_server = id().await?;
    let first = connect(&user, Provider::OpenAi).await?;
    let of_first = id().await?;
    let second = connect(&user, Provider::OpenAi).await?;
    voice::pick(
        &user,
        &app::testing::login(),
        Some((second.id, "gpt-transcribe".to_owned())),
    )
    .await?;
    let of_second = id().await?;
    voice::pick(
        &user,
        &app::testing::login(),
        Some((first.id, "gpt-transcribe".to_owned())),
    )
    .await?;

    assert_ne!(of_server, of_first, "someone else pays");
    assert_ne!(of_first, of_second);
    assert_eq!(id().await?, of_first);

    Ok(())
}

#[laravel::test(app = without_keys)]
async fn a_recording_does_not_follow_a_provider_elsewhere(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let server = own_server(
        "HTTP/1.1 307 Temporary Redirect\r\nlocation: /elsewhere\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
    )
    .await?;
    let id = listening_at(&user, &server.address).await?;

    say(&app, &user, WEBM, Some(&id)).await.assert_status(502);
    assert_eq!(*server.asked.borrow(), ["/v1/audio/transcriptions"]);

    Ok(())
}

#[laravel::test(app = without_keys)]
async fn only_whoever_set_it_up_can_use_a_server_next_to_it(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let other = User::factory().create().await?;
    let server = own_server(HELLO).await?;

    let id = listening_at(&owner, &server.address).await?;
    say(&app, &owner, WEBM, Some(&id)).await.assert_ok();

    let id = listening_at(&other, &server.address).await?;
    let response = say(&app, &other, WEBM, Some(&id)).await;
    response.assert_status(409);
    assert_eq!(
        response.json()["message"],
        "Only the person who set up Nanocrew can use an address on its own network."
    );
    assert_eq!(server.asked.borrow().len(), 1);

    Ok(())
}

#[laravel::test(app = without_keys)]
async fn one_person_can_not_have_many_written_down_at_once(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let server = own_server(HELLO).await?;
    let id = listening_at(&user, &server.address).await?;
    server.open.send_replace(false);

    let others = async {
        let mut asked = server.asked.clone();
        asked.wait_for(|asked| asked.len() == 2).await.expect("two requests");

        let third = say(&app, &user, WEBM, Some(&id)).await;
        third.assert_status(429);
        assert!(third.json()["message"].to_string().contains("last recording"));

        // It's not about anyone else...
        say(&app, &other, WEBM, None).await.assert_status(409);
        server.open.send_replace(true);

        Ok::<_, laravel::Error>(())
    };
    let (first, second, others) = tokio::join!(
        say(&app, &user, WEBM, Some(&id)),
        say(&app, &user, WEBM, Some(&id)),
        others
    );
    others?;
    first.assert_ok();
    second.assert_ok();

    say(&app, &user, WEBM, Some(&id)).await.assert_ok();

    Ok(())
}

#[laravel::test(app = without_keys)]
async fn too_much_sound_is_refused(app: Application) -> laravel::Result<()> {
    let (user, _) = someone_with(Provider::OpenRouter).await?;
    let http = hears(OPENROUTER, json!({ "text": "Hello" }));
    let sized = |megabytes: usize| {
        let mut sound = WEBM.to_vec();
        sound.resize(megabytes * 1024 * 1024, 1);
        sound
    };

    say(&app, &user, &sized(15), None).await.assert_status(413);
    // Not told yet, but the size is fine...
    say(&app, &user, &sized(13), None).await.assert_status(409);
    assert!(http.sent().is_empty());

    Ok(())
}

#[laravel::test(app = without_keys)]
async fn nobody_can_dictate_without_a_break(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    for _ in 0..20 {
        say(&app, &user, WEBM, None).await.assert_status(409);
    }

    say(&app, &user, WEBM, None).await.assert_status(429);

    Ok(())
}

#[laravel::test(app = without_keys)]
async fn a_length_is_never_longer_than_a_recording_can_be(app: Application) -> laravel::Result<()> {
    let (user, _) = someone_with(Provider::OpenRouter).await?;
    let id = voice::card(&user).await?.listener.expect("a listener").id;
    let _http = hears(OPENROUTER, json!({ "text": "Hello" }));

    app.post("/dictation")
        .acting_as(&user)
        .form([("seconds", "4000000000"), ("told", &id)])
        .attach("sound", Attachment::from_data(WEBM.to_vec(), "sound.bin"))
        .await
        .assert_ok();

    assert_eq!(UsageRecord::query().first_or_fail().await?.seconds, Some(600));

    Ok(())
}

/// The other requests give up after half a minute.
#[ignore = "takes more than half a minute"]
#[laravel::test(app = without_keys)]
async fn a_slow_model_gets_its_time(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let server = own_server(HELLO).await?;
    let id = listening_at(&user, &server.address).await?;
    server.open.send_replace(false);

    let (response, ()) = tokio::join!(say(&app, &user, WEBM, Some(&id)), async {
        tokio::time::sleep(std::time::Duration::from_secs(35)).await;
        server.open.send_replace(true);
    });
    response.assert_ok();

    Ok(())
}

#[laravel::test(app = without_keys)]
async fn the_words_come_back_even_if_nobody_can_count_them(app: Application) -> laravel::Result<()> {
    let (user, _) = someone_with(Provider::OpenRouter).await?;
    let id = voice::card(&user).await?.listener.expect("a listener").id;
    let _http = hears(OPENROUTER, json!({ "text": "Hello" }));
    db::query!("DROP TABLE usage_records").statement().await?;

    let response = say(&app, &user, WEBM, Some(&id)).await;
    response.assert_ok();
    assert_eq!(response.json()["text"], "Hello");

    Ok(())
}

#[laravel::test(app = without_keys)]
async fn no_file_is_left_while_a_model_listens(app: Application) -> laravel::Result<()> {
    let (user, _) = someone_with(Provider::OpenRouter).await?;
    let id = voice::card(&user).await?.listener.expect("a listener").id;
    let sound = [WEBM, format!("only here {}", laravel::str::random(24)).as_bytes()].concat();
    let look_for = sound.clone();
    let _http = client::fake()
        .with(OPENROUTER, move |_: &Request| {
            let is_there = std::fs::read_dir(std::env::temp_dir())
                .expect("a folder")
                .flatten()
                .filter(|file| file.file_name().to_string_lossy().starts_with("laravel-upload-"))
                .any(|file| std::fs::read(file.path()).is_ok_and(|bytes| bytes == look_for));

            client::response().json(json!({ "text": if is_there { "still there" } else { "gone" } }))
        })
        .prevent_stray_requests();

    let response = say(&app, &user, &sound, Some(&id)).await;
    response.assert_ok();
    assert_eq!(response.json()["text"], "gone");

    Ok(())
}

/// The sound of someone who's logged out elsewhere goes nowhere any more.
#[laravel::test(app = without_keys)]
async fn it_stops_when_their_login_ends() -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let server = own_server(HELLO).await?;
    server.open.send_replace(false);
    listening_at(&user, &server.address).await?;
    let turn = laravel::resolve::<Turns>().await?.take(user.id).expect("a turn");
    let sound = Sound::read(WEBM.to_vec(), Some(12)).expect("a recording");

    // This one never gets an answer...
    let login = app::testing::ended_login();
    let heard = voice::hear(&user, &login, sound, None, turn);
    let refused = timeout(Duration::from_secs(20), heard).await?;

    assert!(refused.is_err());
    assert_eq!(UsageRecord::query().count().await?, 0);

    Ok(())
}

#[laravel::test(app = without_keys)]
async fn nobody_listens_while_they_paused_everything(app: Application) -> laravel::Result<()> {
    let (user, _) = someone_with(Provider::OpenRouter).await?;
    let http = hears(OPENROUTER, json!({ "text": "Hello" }));
    app.post("/settings/pause").acting_as(&user).await.assert_redirect();

    let refused = say(&app, &user, WEBM, Some(OPENROUTER_ID)).await.text();
    assert!(refused.contains("You paused all your nanos"), "{refused}");
    http.assert_nothing_sent();

    Ok(())
}
