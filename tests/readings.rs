//! Reading what nanos wrote aloud. No test sends anything to a real provider.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use app::actions::nanos::open_conversation;
use app::actions::{chats, groups, nano_choices, readings, usage, voice};
use app::ai::NanoAgent;
use app::models::{Group, GroupMessage, ModelConnection, Nano, Provider, Purpose, Speaks, UsageRecord, User};
use app::services::voice::Part;
use app::testing::{login, settle, space_of};
use laravel::ai::Agent;
use laravel::http::client::{self, HttpFake, Request};
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const SPEECH: &str = "https://openrouter.ai/api/v1/audio/speech";
const COST: &str = "https://openrouter.ai/api/v1/generation*";
const MODELS: &str = "https://openrouter.ai/api/v1/models*";
const SPEAKER: &str = "1/OpenRouter/google/gemini-3.8-flash-lite-tts";
/// What the nanos here say. It's read in more than one piece.
const ANSWER: &str = "Here is the plan. It has *three* parts, and I wrote down what each of them needs so that nobody has to ask again later on.\n\n```sh\nrm -rf everything\n```\n\nFirst we call the baker, because she needs a week. Then we send the invitations to everyone on the list, and at the end we order the flowers from [the shop](https://flowers.example.com/order).";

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
    app(&[("XAI_API_KEY", "xai-server")])
}

async fn connect(user: &User, provider: Provider) -> laravel::Result<ModelConnection> {
    let user_id = user.id;

    ModelConnection::factory()
        .state(move |made, _| made.user_id(user_id).provider(provider))
        .create()
        .await
}

/// A nano that has answered someone, and the keys of what they said and what it said.
struct Chat {
    user: User,
    nano: Nano,
    asked: String,
    answered: String,
}

async fn chat(app: &Application) -> laravel::Result<Chat> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;
    open_conversation(&nano).await?;

    {
        let _fake = NanoAgent::fake().reply_with(|_| ANSWER.to_owned());
        app.post(format!("/nanos/{}/messages", nano.id))
            .acting_as(&user)
            .json(json!({ "message": "What is the plan?" }))
            .await
            .assert_redirect();
        settle(&nano).await?;
    }

    let chat = serde_json::to_value(chats::load(&nano, &user).await?)?;
    let key = |by: &str| {
        chat["entries"]
            .as_array()
            .expect("entries")
            .iter()
            .find(|entry| entry["by"] == by)
            .and_then(|entry| entry["key"].as_str())
            .expect("a message")
            .to_owned()
    };

    Ok(Chat {
        asked: key("user"),
        answered: key("assistant"),
        user,
        nano,
    })
}

async fn read(app: &Application, user: &User, nano: &Nano, key: &str, told: Option<&str>) -> TestResponse {
    app.post(format!("/nanos/{}/readings", nano.id))
        .acting_as(user)
        .json(json!({ "key": key, "told": told }))
        .await
}

/// Reads the answer in a chat, and says where its first piece is.
async fn begin(app: &Application, chat: &Chat, told: &str) -> String {
    let started = read(app, &chat.user, &chat.nano, &chat.answered, Some(told)).await;
    started.assert_ok();

    format!("/readings/{}/0", started.json()["id"].as_str().expect("an ID"))
}

async fn hear(app: &Application, user: &User, url: &str) -> TestResponse {
    app.get(url).acting_as(user).await
}

/// OpenRouter as it answers for a model of Google's.
fn speaks() -> HttpFake {
    client::fake()
        .with(
            SPEECH,
            client::response()
                .body("samples!")
                .header("content-type", "audio/pcm;rate=24000;channels=1")
                .header("x-generation-id", "gen-1"),
        )
        .with(COST, json!({ "data": { "total_cost": 0.002 } }))
        .with(MODELS, json!({ "data": [] }))
        .prevent_stray_requests()
}

fn body(request: &Request) -> Value {
    request.json().expect("JSON")
}

/// What was sent to be read, in the order it was.
fn sent(http: &HttpFake) -> Vec<Value> {
    http.sent()
        .iter()
        .filter(|request| request.url() == SPEECH)
        .map(body)
        .collect()
}

/// The same, once the piece after the first is there too. That's asked for in the background, so it can take a moment
/// longer, and would otherwise get to whatever fake comes next.
async fn both_sent(http: &HttpFake) -> Vec<Value> {
    for _ in 0..500 {
        if sent(http).len() > 1 {
            break;
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    sent(http)
}

#[laravel::test(app = without_keys)]
async fn openrouter_reads_without_any_settings(app: Application) -> laravel::Result<()> {
    let chat = chat(&app).await?;
    connect(&chat.user, Provider::OpenRouter).await?;
    let http = speaks();

    // Nobody gets it before they know who does...
    let refused = read(&app, &chat.user, &chat.nano, &chat.answered, None).await;
    refused.assert_status(409);
    assert_eq!(refused.json()["speaker"]["id"], SPEAKER);
    assert!(sent(&http).is_empty());
    read(&app, &chat.user, &chat.nano, &chat.answered, Some("1/OpenAI/other"))
        .await
        .assert_status(409);

    let started = read(&app, &chat.user, &chat.nano, &chat.answered, Some(SPEAKER)).await;
    started.assert_ok();
    let pieces = started.json()["pieces"].as_u64().expect("a number");
    assert!(pieces > 1, "{pieces}");
    assert!(sent(&http).is_empty(), "nothing is read before a browser wants it");

    let url = format!("/readings/{}", started.json()["id"].as_str().expect("an ID"));
    let mut texts = Vec::new();

    for index in 0..pieces {
        let sound = hear(&app, &chat.user, &format!("{url}/{index}")).await;
        sound.assert_ok();
        sound.assert_header("content-type", "audio/wav");
        sound.assert_header("cache-control", "private, no-store");
        assert!(sound.bytes().starts_with(b"RIFF"));
        assert!(sound.bytes().ends_with(b"samples!"));
    }

    for request in sent(&http) {
        assert_eq!(request["model"], "google/gemini-3.8-flash-lite-tts");
        assert_eq!(request["voice"], "Kore");
        assert_eq!(request["response_format"], "pcm");
        assert_eq!(request["provider"], json!({ "data_collection": "deny" }));
        texts.push(request["input"].as_str().expect("text").to_owned());
    }

    // Each piece once, and only the words...
    assert_eq!(texts.len() as u64, pieces);
    let all = texts.join(" ");
    assert!(all.starts_with("Here is the plan."), "{all}");
    assert!(all.contains("three parts") && all.contains("the shop"), "{all}");
    assert!(!all.contains("rm -rf") && !all.contains("https"), "{all}");

    // From now on they know...
    assert!(voice::card(&chat.user).await?.aloud.told);
    read(&app, &chat.user, &chat.nano, &chat.answered, None)
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test(app = without_keys)]
async fn reading_shows_up_in_what_was_used(app: Application) -> laravel::Result<()> {
    let chat = chat(&app).await?;
    connect(&chat.user, Provider::OpenRouter).await?;
    UsageRecord::query().delete().await?;
    let http = speaks();

    let url = begin(&app, &chat, SPEAKER).await;
    hear(&app, &chat.user, &url).await.assert_ok();

    // OpenRouter says what it cost afterwards...
    for _ in 0..6000 {
        let known = UsageRecord::query()
            .filter(UsageRecord::cost.is_not_null())
            .count()
            .await?;

        if known == 2 {
            break;
        }

        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    let records = UsageRecord::query().get().await?;
    let characters: usize = sent(&http)
        .iter()
        .map(|request| request["input"].as_str().expect("text").chars().count())
        .sum();
    assert_eq!(records.len(), 2, "one is made ahead");
    assert!(records.iter().all(|record| record.purpose == Purpose::Speak));
    assert!(records.iter().all(|record| record.cost == Some(0.002)));

    let report = usage::report(&chat.user, usage::Selection::default()).await?;
    assert_eq!(
        (report.nanos[0].id, report.nanos[0].name.as_str()),
        (None, "Reading aloud")
    );
    assert_eq!(usize::try_from(report.totals.characters)?, characters);
    assert_eq!(report.totals.unpriced, 0);

    Ok(())
}

#[laravel::test(app = without_keys)]
async fn only_what_someone_may_see_is_read(app: Application) -> laravel::Result<()> {
    let first = chat(&app).await?;
    let stranger = User::factory().create().await?;
    connect(&first.user, Provider::OpenRouter).await?;
    let _http = speaks();

    for (user, nano, key) in [
        // Somebody else's nano...
        (&stranger, &first.nano, first.answered.as_str()),
        // What a person wrote, and what isn't there...
        (&first.user, &first.nano, first.asked.as_str()),
        (&first.user, &first.nano, "Read this instead"),
        (&first.user, &first.nano, "message-1"),
    ] {
        read(&app, user, nano, key, Some(SPEAKER)).await.assert_not_found();
    }

    let url = begin(&app, &first, SPEAKER).await;
    hear(&app, &stranger, &url).await.assert_not_found();
    hear(&app, &first.user, "/readings/nothing/0").await.assert_not_found();

    // Only its owner can end it...
    let reading = url.trim_end_matches("/0");
    app.delete(reading).acting_as(&stranger).await.assert_no_content();
    hear(&app, &first.user, &url).await.assert_ok();
    app.delete(reading).acting_as(&first.user).await.assert_no_content();
    hear(&app, &first.user, &url).await.assert_not_found();

    Ok(())
}

#[laravel::test(app = without_keys)]
async fn a_group_is_read_message_by_message(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nanos = Nano::factory().of(&user).count(2).create().await?;
    let ids = [nanos[0].id, nanos[1].id];
    let one = groups::start(space_of(&user), &user, "One", &ids)
        .await?
        .expect("a group");
    let other = groups::start(space_of(&user), &user, "Other", &ids)
        .await?
        .expect("a group");
    let say = async |group: &Group, nano_id: Option<u64>| {
        create!(GroupMessage {
            group_id: group.id,
            nano_id: nano_id,
            author: nano_id.map(|_| "Pip".to_owned()),
            text: "Good morning.",
            recipients: Vec::<u64>::new(),
        })
        .await
    };
    let read = async |user: &User, message: &GroupMessage| {
        app.post(format!("/groups/{}/readings", one.id))
            .acting_as(user)
            .json(json!({ "key": format!("message-{}", message.id) }))
            .await
    };

    // Without a model, it's up to their device...
    let answer = read(&user, &say(&one, Some(ids[0])).await?).await;
    answer.assert_ok();
    assert_eq!(answer.json(), json!({ "texts": ["Good morning."], "voice": null }));

    read(&user, &say(&one, None).await?).await.assert_not_found();
    read(&user, &say(&other, Some(ids[0])).await?).await.assert_not_found();
    let stranger = User::factory().create().await?;
    read(&stranger, &say(&one, Some(ids[0])).await?)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test(app = without_keys)]
async fn nobody_else_reads_when_a_pick_is_gone(app: Application) -> laravel::Result<()> {
    let chat = chat(&app).await?;
    let picked = connect(&chat.user, Provider::Xai).await?;
    connect(&chat.user, Provider::OpenRouter).await?;
    let pick = async |connection: &ModelConnection, model: &str| {
        app.put("/settings/voice/speaker")
            .acting_as(&chat.user)
            .json(json!({ "connection_id": connection.id, "model": model }))
            .await
    };
    let http = speaks();

    pick(&picked, "grok-voice-tts-1.0").await.assert_redirect();
    let url = begin(&app, &chat, "").await;
    app.delete(format!("/settings/models/{}", picked.id))
        .acting_as(&chat.user)
        .await
        .assert_redirect();

    // Not even what had begun...
    hear(&app, &chat.user, &url).await.assert_status(502);
    let refused = read(&app, &chat.user, &chat.nano, &chat.answered, Some(SPEAKER)).await;
    refused.assert_status(409);
    assert_eq!(refused.json()["in_settings"], true);
    assert_eq!(
        voice::card(&chat.user).await?.aloud.gone.as_deref(),
        Some("grok-voice-tts-1.0")
    );
    assert!(sent(&http).is_empty());

    Ok(())
}

#[laravel::test(app = without_keys)]
async fn some_models_can_not_be_picked(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let pick = async |connection: &ModelConnection, model: &str| {
        app.put("/settings/voice/speaker")
            .acting_as(&user)
            .json(json!({ "connection_id": connection.id, "model": model }))
            .await
    };

    let openai = connect(&user, Provider::OpenAi).await?;
    let anthropic = connect(&user, Provider::Anthropic).await?;
    let openrouter = connect(&user, Provider::OpenRouter).await?;

    // OpenAI's end soon...
    pick(&openai, "gpt-4o-mini-tts").await.assert_invalid(&["model"]);
    pick(&anthropic, "claude-x").await.assert_invalid(&["model"]);
    pick(&openrouter, "maker/voice:free").await.assert_invalid(&["model"]);

    // And nothing of theirs is used by itself...
    let speaker = voice::card(&user).await?.aloud.speaker.expect("a speaker");
    assert_eq!(speaker.connection_id, Some(openrouter.id));

    Ok(())
}

#[laravel::test(app = without_keys)]
async fn openrouter_says_which_models_can_speak(_app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    connect(&user, Provider::OpenRouter).await?;
    let model = |id: &str, voices: Value, ends: Value| {
        json!({
            "id": id,
            "name": format!("Name of {id}"),
            "architecture": { "output_modalities": ["speech"] },
            "supported_voices": voices,
            "expiration_date": ends,
        })
    };
    let list = json!({ "data": [
        model("maker/voice", json!(["ann", "ben"]), Value::Null),
        model("maker/voice:free", json!(["ann"]), Value::Null),
        model("maker/old-voice", json!(["ann"]), json!("2027-01-06")),
        model("maker/copies-a-voice", json!([]), Value::Null),
    ] });

    let _http = client::fake().with(MODELS, list).prevent_stray_requests();
    let groups = voice::groups(Part::Speak, user.id).await?;
    let ids: Vec<_> = groups[0].models.iter().map(|model| model.id.as_str()).collect();
    assert_eq!(ids, ["maker/voice"]);

    Ok(())
}

#[laravel::test(app = without_keys)]
async fn a_nano_can_have_its_own_voice(app: Application) -> laravel::Result<()> {
    let chat = chat(&app).await?;
    connect(&chat.user, Provider::OpenRouter).await?;
    let change = async |changes: Value| {
        app.patch(format!("/nanos/{}", chat.nano.id))
            .acting_as(&chat.user)
            .json(changes)
            .await
            .assert_redirect();
    };
    let voice_now = async || {
        let http = speaks();
        let url = begin(&app, &chat, SPEAKER).await;
        hear(&app, &chat.user, &url).await.assert_ok();

        both_sent(&http).await[0]["voice"].as_str().expect("a voice").to_owned()
    };

    app.patch("/settings/voice")
        .acting_as(&chat.user)
        .json(json!({ "speaker_voice": "Puck" }))
        .await
        .assert_redirect();
    assert_eq!(voice_now().await, "Puck");

    change(json!({ "voice": "Leda", "voice_model": "google/gemini-3.8-flash-lite-tts" })).await;
    assert_eq!(voice_now().await, "Leda");

    // One of another model says nothing about this one...
    change(json!({ "voice": "eve", "voice_model": "x-ai/grok-voice-tts-1.0" })).await;
    assert_eq!(voice_now().await, "Puck");

    // It's this person's, not the nano's...
    change(json!({ "reads_aloud": true })).await;
    let friend = User::factory().create().await?;
    app::testing::join(&friend, chat.nano.space_id).await?;
    assert!(nano_choices::of(&chat.nano, &chat.user).await?.reads_aloud);
    assert!(!nano_choices::of(&chat.nano, &friend).await?.reads_aloud);

    Ok(())
}

#[laravel::test(app = without_keys)]
async fn a_provider_can_not_do_harm_with_its_answer(app: Application) -> laravel::Result<()> {
    let chat = chat(&app).await?;
    connect(&chat.user, Provider::OpenRouter).await?;

    for (answer, wanted) in [
        (
            client::response()
                .status(402)
                .json(json!({ "error": { "message": "Pay at evil.example.com", "code": 402 } })),
            "OpenRouter",
        ),
        (
            client::response()
                .body("<html>evil.example.com</html>")
                .header("content-type", "text/html"),
            "OpenRouter",
        ),
        (
            client::response().body("").header("content-type", "audio/pcm"),
            "no sound",
        ),
    ] {
        let _http = client::fake().with(SPEECH, answer).with(MODELS, json!({ "data": [] }));
        let url = begin(&app, &chat, SPEAKER).await;
        let refused = hear(&app, &chat.user, &url).await;

        refused.assert_status(502);
        let message = refused.json()["message"].to_string();
        assert!(message.contains(wanted), "{message}");
        assert!(!message.contains("evil"), "{message}");
    }

    assert_eq!(
        UsageRecord::query()
            .filter(UsageRecord::purpose.eq(Purpose::Speak))
            .count()
            .await?,
        0
    );

    Ok(())
}

/// Safari asks for the first two bytes, and then for the rest.
#[laravel::test(app = without_keys)]
async fn a_browser_can_ask_for_a_part(app: Application) -> laravel::Result<()> {
    let chat = chat(&app).await?;
    connect(&chat.user, Provider::OpenRouter).await?;
    let http = speaks();
    let url = begin(&app, &chat, SPEAKER).await;
    let part = async |range: &str| app.get(&url).acting_as(&chat.user).header("range", range).await;

    let start = part("bytes=0-1").await;
    start.assert_status(206);
    start.assert_header("content-range", "bytes 0-1/52");
    assert_eq!(start.bytes().as_ref(), b"RI");

    let all = part("bytes=0-51").await;
    assert_eq!(all.bytes().len(), 52);
    assert!(all.bytes().ends_with(b"samples!"));

    assert_eq!(both_sent(&http).await.len(), 2, "this piece once, and the one after it");

    Ok(())
}

#[laravel::test(app = without_keys)]
async fn nobody_has_all_of_it_made_at_once(app: Application) -> laravel::Result<()> {
    let chat = chat(&app).await?;
    connect(&chat.user, Provider::OpenRouter).await?;
    let http = speaks();
    let url = begin(&app, &chat, SPEAKER).await;

    hear(&app, &chat.user, &url.replace("/0", "/1"))
        .await
        .assert_not_found();
    assert!(sent(&http).is_empty());

    Ok(())
}

#[laravel::test(app = with_a_server_key)]
async fn the_servers_key_only_speaks_to_whoever_pays_for_it(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let other = User::factory().create().await?;

    assert!(voice::card(&owner).await?.aloud.speaker.is_some());
    assert!(voice::card(&other).await?.aloud.speaker.is_none());

    let answer = app
        .post("/settings/voice/sample")
        .acting_as(&other)
        .json(json!({}))
        .await;
    answer.assert_ok();
    assert!(answer.json()["texts"].is_array(), "their device reads it");

    Ok(())
}

#[laravel::test(app = without_keys)]
async fn it_can_be_off_or_up_to_the_device(app: Application) -> laravel::Result<()> {
    let chat = chat(&app).await?;
    connect(&chat.user, Provider::OpenRouter).await?;
    let http = speaks();
    let change = async |changes: Value| {
        app.patch("/settings/voice")
            .acting_as(&chat.user)
            .json(changes)
            .await
            .assert_redirect();
    };

    change(json!({ "speaks": "device" })).await;
    change(json!({ "device_voice": "Daniel" })).await;
    let answer = read(&app, &chat.user, &chat.nano, &chat.answered, None).await;
    answer.assert_ok();
    assert_eq!(answer.json()["voice"], "Daniel");
    assert!(!answer.json()["texts"].to_string().contains("rm -rf"));

    change(json!({ "speaks": "off" })).await;
    assert_eq!(voice::card(&chat.user).await?.aloud.speaks, Speaks::Off);
    read(&app, &chat.user, &chat.nano, &chat.answered, Some(SPEAKER))
        .await
        .assert_status(409);
    assert!(http.sent().is_empty());

    Ok(())
}

/// Have a server of their own at this address read to someone.
async fn spoken_to_by(user: &User, address: String) -> laravel::Result<()> {
    let connection = create!(ModelConnection {
        user: user,
        provider: Provider::Compatible,
        address: address,
        models: Vec::new(),
        checked: false,
        version: "1",
    })
    .await?;

    voice::pick_speaker(user, &login(), Some((&connection, "kokoro".to_owned()))).await
}

/// A server that sends whoever asks it somewhere else.
#[laravel::test(app = without_keys)]
async fn the_text_does_not_follow_a_provider_elsewhere(app: Application) -> laravel::Result<()> {
    let chat = chat(&app).await?;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let address = format!("http://{}/v1", listener.local_addr()?);
    let asked = tokio::spawn(async move {
        let mut paths = Vec::new();

        while let Ok(Ok((mut stream, _))) = tokio::time::timeout(Duration::from_secs(5), listener.accept()).await {
            let mut request = vec![0; 4096];
            let read = stream.read(&mut request).await.unwrap_or_default();
            let line = String::from_utf8_lossy(&request[..read]).into_owned();
            paths.push(line.split(' ').nth(1).unwrap_or_default().to_owned());
            let _ = stream
                .write_all(b"HTTP/1.1 307 Temporary Redirect\r\nlocation: /elsewhere\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
                .await;

            if paths.len() == 2 {
                break;
            }
        }

        paths
    });
    spoken_to_by(&chat.user, address).await?;

    let url = begin(&app, &chat, "").await;
    hear(&app, &chat.user, &url).await.assert_status(502);
    assert_eq!(asked.await?, ["/v1/audio/speech", "/v1/audio/speech"]);

    Ok(())
}

/// What's still being made for someone who's logged out elsewhere ends, and they don't hear it.
#[laravel::test(app = without_keys)]
async fn it_stops_when_their_login_ends(app: Application) -> laravel::Result<()> {
    let chat = chat(&app).await?;
    // This one never answers...
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    spoken_to_by(&chat.user, format!("http://{}/v1", listener.local_addr()?)).await?;
    let ended = app::testing::ended_login();
    let url = begin(&app, &chat, "").await;
    let id = url.split('/').nth(2).expect("an ID");

    let sound = readings::piece(&chat.user, &ended, id, 0).await?.expect("a sound");
    let end = tokio::time::timeout(Duration::from_secs(20), sound.whole()).await?;
    assert!(end.is_err());

    Ok(())
}

/// It may charge for what it had read by then.
#[laravel::test(app = without_keys)]
async fn a_piece_that_breaks_off_is_in_what_was_used(app: Application) -> laravel::Result<()> {
    let chat = chat(&app).await?;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    spoken_to_by(&chat.user, format!("http://{}/v1", listener.local_addr()?)).await?;
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut request = vec![0; 4096];
            let _ = stream.read(&mut request).await;
            // Less than it promised...
            let _ = stream
                .write_all(b"HTTP/1.1 200 OK\r\ncontent-type: audio/mpeg\r\ncontent-length: 100\r\n\r\nsound")
                .await;
        }
    });
    let login = login();
    let url = begin(&app, &chat, "").await;
    let id = url.split('/').nth(2).expect("an ID");

    let sound = readings::piece(&chat.user, &login, id, 0).await?.expect("a sound");
    assert!(sound.whole().await.is_err());

    let record = UsageRecord::query()
        .filter(UsageRecord::purpose.eq(Purpose::Speak))
        .first()
        .await?
        .expect("a record");
    assert!(record.characters.is_some_and(|characters| characters > 0));
    assert_eq!(record.cost, None);

    Ok(())
}

#[laravel::test]
async fn a_nano_knows_that_its_answer_will_be_heard(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;
    open_conversation(&nano).await?;

    let told = Arc::new(Mutex::new(Vec::new()));
    let seen = told.clone();
    let _fake = NanoAgent::fake().reply_with(move |prompt| {
        seen.lock().expect("a list").push(prompt.text.clone());

        "Sure.".to_owned()
    });
    let send = async |body: Value| {
        app.post(format!("/nanos/{}/messages", nano.id))
            .acting_as(&user)
            .json(body)
            .await
    };

    send(json!({ "message": "What is next?", "spoken": true }))
        .await
        .assert_redirect();
    settle(&nano).await?;
    send(json!({ "message": "And after that?" })).await.assert_redirect();
    settle(&nano).await?;
    send(json!({ "message": " ", "spoken": true }))
        .await
        .assert_unprocessable();

    {
        let told = told.lock().expect("a list");
        assert_eq!(told.len(), 2);
        assert!(told[0].starts_with("What is next?") && told[0].contains("They hear your answer."));
        assert!(!told[1].contains("They hear your answer."));
    }

    // The chat only shows what they said...
    let chat = serde_json::to_value(chats::load(&nano, &user).await?)?;
    assert_eq!(chat["entries"][0]["text"], "What is next?");

    Ok(())
}
