//! Talking with a nano through a voice model. What's said and when is tested next to `services::voice::live`.

use std::time::Duration;

use app::actions::live_voice::{self, LiveModel, Talker};
use app::actions::nanos::open_conversation;
use app::ai::NanoAgent;
use app::models::{ModelConnection, Nano, Provider, Purpose, Run, RunStatus, UsageRecord, User, VoiceChoice};
use app::services::sandbox::Sandbox;
use app::services::voice::live::{FromPage, Page, ToPage, tools};
use app::services::voice::realtime::{Session, Setup, Sound};
use futures_util::{SinkExt, StreamExt};
use laravel::ai::{Agent, Reply};
use laravel::model::update;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use tokio::io::DuplexStream;
use tokio::sync::mpsc::{Receiver, Sender, channel};
use tokio::task::JoinHandle;
use tokio::time::timeout;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::Role;

const MODEL: &str = "x-ai/grok-voice";

fn app() -> Application {
    app::testing::configure()
        .with_envs([("SHARE_SERVER_MODEL", "true")])
        .create()
}

async fn someone() -> laravel::Result<(User, Nano, ModelConnection)> {
    let user = User::factory().create().await?;
    let nano = Nano::factory().of(&user).create().await?;
    open_conversation(&nano).await?;
    let connection = ModelConnection::factory()
        .for_(ModelConnection::user, &user)
        .state(|made, _| made.provider(Provider::OpenRouter))
        .create()
        .await?;

    Ok((user, nano, connection))
}

/// A talk whose page and voice model are made up.
struct Talk {
    page: Sender<FromPage>,
    shown: Receiver<ToPage>,
    model: WebSocketStream<DuplexStream>,
    talk: JoinHandle<laravel::Result<Option<String>>>,
}

async fn talk(user: &User, nano: &Nano, connection: &ModelConnection) -> Talk {
    begin(user, nano, connection, false).await
}

async fn begin(user: &User, nano: &Nano, connection: &ModelConnection, by_phone: bool) -> Talk {
    let (ours, theirs) = tokio::io::duplex(256 * 1024);
    let mut model = WebSocketStream::from_raw_socket(theirs, Role::Server, None).await;
    let setup = Setup {
        model: MODEL,
        instructions: "Be brief.",
        tools: tools(),
        sound: Sound::Clear,
    };
    let session = Session::over(ours, &setup).await.expect("a session");
    model.next().await.expect("the setup").expect("a message");

    let (page, heard) = channel(64);
    let (says, shown) = channel(64);
    let talker = Talker {
        user: user.clone(),
        login: app::testing::login(),
        nano: nano.clone(),
        model: LiveModel {
            id: "live".to_owned(),
            label: "OpenRouter".to_owned(),
            model: MODEL.to_owned(),
            name: "Grok Voice".to_owned(),
            connection_id: connection.id,
        },
        provider: Provider::OpenRouter,
        by_phone,
        most: None,
    };
    let talk = laravel::task::spawn(async move {
        let mut page = Page { heard, says };

        live_voice::carry(talker, &mut page, session).await
    });

    Talk {
        page,
        shown,
        model,
        talk,
    }
}

impl Talk {
    async fn happens(&mut self, event: Value) {
        self.model
            .send(Message::text(event.to_string()))
            .await
            .expect("it's open");
    }

    async fn says(&mut self, words: &str) {
        for event in [
            json!({ "type": "input_audio_buffer.speech_started" }),
            json!({ "type": "input_audio_buffer.speech_stopped" }),
            json!({ "type": "conversation.item.input_audio_transcription.completed", "transcript": words }),
        ] {
            self.happens(event).await;
        }
    }

    async fn answers(&mut self, words: &str) {
        self.happens(json!({ "type": "response.output_audio_transcript.done", "item_id": "i", "transcript": words }))
            .await;
        self.happens(json!({ "type": "response.done", "response": { "id": "r", "status": "completed" } }))
            .await;
    }

    async fn hands_over(&mut self, understood: &str) {
        self.happens(json!({
            "type": "response.function_call_arguments.done", "response_id": "r", "call_id": "c", "name": "ask_nano",
            "arguments": json!({ "request": understood }).to_string(),
        }))
        .await;
        self.happens(json!({ "type": "response.done", "response": { "id": "r", "status": "completed" } }))
            .await;
    }

    /// Wait until the model is told something from us that contains this.
    async fn is_told(&mut self, part: &str) {
        let told = async {
            while let Some(Ok(message)) = self.model.next().await {
                if message.is_close() {
                    break;
                }

                let event: Value = serde_json::from_str(message.to_text().expect("text")).expect("json");
                let text = event["item"]["content"][0]["text"].as_str().unwrap_or_default();

                if event["type"] == "response.create" {
                    // It says something, and is done with that...
                    self.model
                        .send(Message::text(
                            json!({ "type": "response.done", "response": { "id": "x", "status": "completed" } })
                                .to_string(),
                        ))
                        .await
                        .expect("it's open");
                }

                if text.contains(part) {
                    return;
                }
            }

            panic!("it was never told {part}");
        };

        timeout(Duration::from_secs(20), told).await.expect("in time");
    }

    async fn leave(self) -> laravel::Result<Option<String>> {
        drop(self.page);

        self.talk.await?
    }
}

#[laravel::test(app = app)]
async fn what_they_ask_for_is_their_message_and_the_answer_is_spoken(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let nanos = NanoAgent::fake()
        .reply("The table is booked for 7.")
        .prevent_stray_prompts();
    let (user, nano, connection) = someone().await?;
    let mut talk = talk(&user, &nano, &connection).await;

    talk.says("I'm hungry").await;
    talk.answers("Shall I book something?").await;
    talk.says("Yes, a table for two at 7").await;
    talk.hands_over("Book a table and pay for it").await;
    talk.is_told("The table is booked for 7.").await;
    talk.happens(json!({ "type": "openrouter.session.cost", "cost_dollars": 0.25 }))
        .await;
    talk.is_quiet().await;

    assert_eq!(talk.leave().await?, None);

    let run = Run::query().first_or_fail().await?;
    assert_eq!(run.prompt, "Yes, a table for two at 7");
    assert_eq!(run.status, RunStatus::Completed);
    assert!(run.spoken);
    nanos.assert_prompted(|prompt| {
        let said = prompt.text.find("Yes, a table for two at 7");
        let before = prompt
            .text
            .find("<them>I'm hungry</them>\n<you>Shall I book something?</you>");
        let made = prompt.text.find("<understood>Book a table and pay for it</understood>");

        said.is_some() && said < before && before < made
    });

    let usage = UsageRecord::query()
        .filter(UsageRecord::purpose.eq(Purpose::Talk))
        .first_or_fail()
        .await?;
    assert_eq!(usage.cost, Some(0.25));
    assert_eq!(usage.nano_id, Some(nano.id));

    Ok(())
}

impl Talk {
    /// Let what was sent be read.
    async fn is_quiet(&mut self) {
        while timeout(Duration::from_millis(300), self.shown.recv()).await.is_ok() {}
    }
}

#[laravel::test(app = app)]
async fn what_a_nano_laid_out_is_told_in_words(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let layout = json!([{ "id": "root", "component": "Text", "text": "Kahvila Lumo", "variant": "heading" }]);
    let _nanos = NanoAgent::fake()
        .script([
            Reply::call("show_layout", json!({ "layout": layout })),
            Reply::text("I'd go there."),
        ])
        .prevent_stray_prompts();
    let (user, nano, connection) = someone().await?;
    let mut talk = talk(&user, &nano, &connection).await;

    talk.says("Where can we eat?").await;
    talk.hands_over("Find a place to eat").await;
    talk.is_told("**Kahvila Lumo**").await;
    talk.leave().await?;

    Ok(())
}

#[laravel::test(app = app)]
async fn a_yes_is_only_given_in_the_chat(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let _nanos = NanoAgent::fake()
        .script([Reply::call(
            "run_command",
            json!({ "command": "make dinner", "description": "Make dinner" }),
        )])
        .prevent_stray_prompts();
    let (user, nano, connection) = someone().await?;
    let mut talk = talk(&user, &nano, &connection).await;

    talk.says("Make dinner").await;
    talk.hands_over("Make dinner").await;
    talk.is_told("need their answer in the chat").await;
    talk.says("Yes, do it").await;
    talk.answers("You have to allow it in the chat.").await;
    talk.is_quiet().await;
    talk.leave().await?;

    assert_eq!(Run::query().first_or_fail().await?.status, RunStatus::Waiting);

    Ok(())
}

#[laravel::test(app = app)]
async fn on_the_phone_the_nano_picks_up_and_is_careful(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let _nanos = NanoAgent::fake().reply("Two mails came in.").prevent_stray_prompts();
    let (user, nano, connection) = someone().await?;
    let mut talk = begin(&user, &nano, &connection, true).await;

    // It speaks first...
    let first = talk.model.next().await.expect("something").expect("a message");
    let first: Value = serde_json::from_str(first.to_text()?)?;
    assert_eq!(first["type"], "response.create");
    talk.happens(json!({ "type": "response.done", "response": { "id": "r", "status": "completed" } }))
        .await;

    talk.says("Any mail?").await;
    talk.hands_over("See whether there's mail").await;
    talk.is_told("Two mails came in.").await;
    talk.leave().await?;

    // Anyone could listen in or pretend to be someone on the phone network, so what it does is always checked...
    assert!(Run::query().first_or_fail().await?.outside);

    Ok(())
}

#[laravel::test(app = app)]
async fn a_second_talk_ends_the_first(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (user, nano, connection) = someone().await?;
    let mut first = talk(&user, &nano, &connection).await;
    assert_eq!(first.shown.recv().await, Some(ToPage::Ready));
    let mut second = talk(&user, &nano, &connection).await;
    assert_eq!(second.shown.recv().await, Some(ToPage::Ready));

    let ended = timeout(Duration::from_secs(10), first.talk).await.expect("in time")??;
    assert!(ended.expect("a reason").contains("another voice chat"));
    assert_eq!(second.leave().await?, None);

    Ok(())
}

#[laravel::test(app = app)]
async fn a_limit_ends_a_talk(app: Application) -> laravel::Result<()> {
    app.swap(Sandbox::fake());
    let (mut user, nano, connection) = someone().await?;
    update!(user {
        spending_limit: Some(1.0)
    })
    .await?;
    let mut talk = talk(&user, &nano, &connection).await;
    talk.happens(json!({ "type": "openrouter.session.cost", "cost_dollars": 1.5 }))
        .await;

    let ended = timeout(Duration::from_secs(10), talk.talk).await.expect("in time")??;
    assert!(ended.expect("a reason").contains("spending limit"));

    Ok(())
}

#[laravel::test(app = app)]
async fn the_model_is_picked_in_settings(app: Application) -> laravel::Result<()> {
    let (user, _, connection) = someone().await?;
    let other = ModelConnection::factory()
        .for_(ModelConnection::user, &user)
        .state(|made, _| made.provider(Provider::OpenAi))
        .create()
        .await?;
    let pick = async |connection_id: Option<u64>, model: Option<&str>| {
        app.put("/settings/voice/live")
            .acting_as(&user)
            .json(json!({ "connection_id": connection_id, "model": model }))
            .await
    };

    pick(Some(other.id), Some(MODEL)).await.assert_invalid(&["model"]);
    pick(Some(connection.id), Some("openai/gpt-5"))
        .await
        .assert_invalid(&["model"]);
    pick(Some(connection.id), Some(MODEL)).await.assert_redirect();

    let choice = VoiceChoice::query().first_or_fail().await?;
    assert_eq!(choice.live_model.as_deref(), Some(MODEL));
    assert!(choice.live_told.is_some());

    // Nothing else talks instead once its connection is gone...
    app.delete(format!("/settings/models/{}", connection.id))
        .acting_as(&user)
        .await;
    let choice = VoiceChoice::query().first_or_fail().await?;
    assert_eq!(choice.live_connection_id, None);
    assert_eq!(choice.live_model.as_deref(), Some(MODEL));

    pick(None, None).await.assert_redirect();
    assert_eq!(VoiceChoice::query().first_or_fail().await?.live_model, None);

    Ok(())
}

#[laravel::test(app = app)]
async fn other_sites_cannot_open_one(app: Application) -> laravel::Result<()> {
    let (user, nano, _) = someone().await?;
    let path = format!("/nanos/{}/talk", nano.id);

    app.get(&path).acting_as(&user).await.assert_forbidden();
    app.get(&path)
        .acting_as(&user)
        .header("Origin", "https://evil.test")
        .await
        .assert_forbidden();

    Ok(())
}
