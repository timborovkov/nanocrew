//! A voice model that listens and speaks at the same time, over one open line. It's what talks on the phone, and in
//! a voice chat if someone picks one for that.
//!
//! OpenAI's events, which OpenRouter speaks for most models that can do this.

use std::collections::HashMap;

use futures_util::{SinkExt, StreamExt};
use laravel::http::client::reqwest::{Upgraded, Url};
use serde_json::{Value, json};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;

use crate::services::chat_line;

const ADDRESS: &str = "wss://openrouter.ai/api/alpha/realtime";

/// The models that take and give sound as a phone and a browser do, use tools, and write down the other side.
pub const MODELS: [(&str, &str); 4] = [
    ("openai/gpt-realtime-2.1", "GPT Realtime 2.1"),
    ("openai/gpt-realtime-2.1-mini", "GPT Realtime 2.1 mini"),
    ("x-ai/grok-voice", "Grok Voice"),
    ("elevenlabs/realtime-v1-mini", "ElevenLabs Realtime v1 Mini"),
];

/// How the sound is sent, both ways.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    /// G.711 (µ-law, 8 kHz).
    Phone,
    /// 16 bits at 24 kHz.
    Clear,
}

impl Sound {
    fn format(self) -> Value {
        match self {
            Self::Phone => json!({ "type": "audio/pcmu" }),
            Self::Clear => json!({ "type": "audio/pcm", "rate": 24_000 }),
        }
    }
}

/// How a session is to be.
pub struct Setup<'a> {
    pub model: &'a str,
    pub instructions: &'a str,
    pub tools: Value,
    pub sound: Sound,
}

/// Something the model wants done.
#[derive(Debug, PartialEq)]
pub struct Wish {
    pub id: String,
    pub tool: String,
    pub arguments: Value,
}

#[derive(Debug, PartialEq)]
pub enum Event {
    /// A piece of what it says, in base64.
    Sound { item: String, sound: String },
    /// The other side began to speak, so what it was saying is over.
    Interrupted,
    /// What the other side said.
    Heard(String),
    /// What it said itself.
    Said { item: String, text: String },
    /// What it wants done before it goes on. Answer all of them, and then `go_on`.
    Wishes(Vec<Wish>),
    /// What the session cost so far, in dollars.
    Cost(f64),
    /// It's over, and why if it wasn't meant to be.
    Closed(Option<String>),
}

pub struct Session<S = Upgraded> {
    stream: WebSocketStream<S>,
    /// What it wanted in answers that it hasn't finished yet. One that's cut off wants nothing any more.
    wishes: HashMap<String, Vec<Wish>>,
    problem: Option<String>,
    /// Whether it's giving an answer, or the other side speaks. It can't begin another one then.
    is_answering: bool,
    is_listening: bool,
    /// Whether it still has to go on, once it can.
    goes_on: bool,
}

/// Where to reach a model. OpenRouter can also send OpenAI's to Azure, which takes no sound from a phone and turns
/// down the whole setup, because it can't write down the other side.
fn address(model: &str) -> Option<Url> {
    let mut address = Url::parse_with_params(ADDRESS, [("model", model)]).ok()?;

    if model.starts_with("openai/") {
        address
            .query_pairs_mut()
            .append_pair("provider", &json!({ "only": ["openai"] }).to_string());
    }

    Some(address)
}

/// Open a session with a key from OpenRouter.
pub async fn open(key: &str, setup: &Setup<'_>) -> Option<Session> {
    let address = address(setup.model)?;
    let stream = chat_line::connect_with(&address, Some(key)).await?;

    Session::over(stream, setup).await
}

impl<S: AsyncRead + AsyncWrite + Unpin> Session<S> {
    /// For a test too, over anything that both ends can read and write.
    pub async fn over(stream: S, setup: &Setup<'_>) -> Option<Self> {
        let mut session = Self {
            stream: chat_line::over(stream).await,
            wishes: HashMap::new(),
            problem: None,
            is_answering: false,
            is_listening: false,
            goes_on: false,
        };
        // Only OpenAI's own wants to be told which model writes down the other side...
        let writes = if setup.model.starts_with("openai/") {
            json!({ "model": "gpt-transcribe" })
        } else {
            json!({})
        };

        session
            .send(&json!({
                "type": "session.update",
                "session": {
                    "type": "realtime",
                    "instructions": setup.instructions,
                    "output_modalities": ["audio"],
                    "audio": {
                        "input": {
                            "format": setup.sound.format(),
                            "turn_detection": { "type": "server_vad" },
                            "transcription": writes,
                        },
                        "output": { "format": setup.sound.format() },
                    },
                    "tools": setup.tools,
                    "tool_choice": "auto",
                },
            }))
            .await?;

        Some(session)
    }

    /// The next thing that matters.
    pub async fn next(&mut self) -> Event {
        loop {
            match self.stream.next().await {
                Some(Ok(Message::Text(text))) => {
                    let event = self.read(&text);

                    // If the line is gone, reading says so...
                    let _ = self.begin().await;

                    if let Some(event) = event {
                        return event;
                    }
                }
                Some(Ok(Message::Close(_)) | Err(_)) | None => return Event::Closed(self.problem.take()),
                Some(Ok(_)) => {}
            }
        }
    }

    /// Let it hear this, in base64.
    pub async fn hear(&mut self, sound: &str) -> Option<()> {
        self.send(&json!({ "type": "input_audio_buffer.append", "audio": sound }))
            .await
    }

    /// Tell it something that isn't from the other side of the line.
    pub async fn tell(&mut self, text: &str) -> Option<()> {
        self.send(&json!({
            "type": "conversation.item.create",
            "item": { "type": "message", "role": "system", "content": [{ "type": "input_text", "text": text }] },
        }))
        .await
    }

    pub async fn answer(&mut self, wish: &str, text: &str) -> Option<()> {
        self.send(&json!({
            "type": "conversation.item.create",
            "item": { "type": "function_call_output", "call_id": wish, "output": text },
        }))
        .await
    }

    /// Have it speak, or do the next thing, as soon as nobody speaks.
    pub async fn go_on(&mut self) -> Option<()> {
        self.goes_on = true;

        self.begin().await
    }

    async fn begin(&mut self) -> Option<()> {
        if !self.goes_on || self.is_answering || self.is_listening {
            return Some(());
        }

        self.goes_on = false;
        self.is_answering = true;

        self.send(&json!({ "type": "response.create" })).await
    }

    /// Say how much of something was heard before it was cut off, so that the model doesn't count on the rest.
    pub async fn cut(&mut self, item: &str, ms: u32) -> Option<()> {
        self.send(&json!({
            "type": "conversation.item.truncate",
            "item_id": item,
            "content_index": 0,
            "audio_end_ms": ms,
        }))
        .await
    }

    /// Stop what it's saying.
    pub async fn stop(&mut self) -> Option<()> {
        if !self.is_answering {
            return Some(());
        }

        self.send(&json!({ "type": "response.cancel" })).await
    }

    pub async fn close(&mut self) {
        let _ = self.stream.close(None).await;
    }

    async fn send(&mut self, event: &Value) -> Option<()> {
        self.stream.send(Message::text(event.to_string())).await.ok()
    }

    fn read(&mut self, text: &str) -> Option<Event> {
        let event: Value = serde_json::from_str(text).ok()?;
        let word = |name: &str| event[name].as_str().map(ToOwned::to_owned);

        match event["type"].as_str()? {
            "response.output_audio.delta" => Some(Event::Sound {
                item: word("item_id").unwrap_or_default(),
                sound: word("delta")?,
            }),
            "input_audio_buffer.speech_started" => {
                self.is_listening = true;

                Some(Event::Interrupted)
            }
            "input_audio_buffer.speech_stopped" => {
                self.is_listening = false;
                // It answers that by itself, knowing everything until here...
                self.is_answering = true;
                self.goes_on = false;

                None
            }
            "response.created" => {
                self.is_answering = true;

                None
            }
            "conversation.item.input_audio_transcription.completed" => {
                word("transcript").and_then(spoken).map(Event::Heard)
            }
            "response.output_audio_transcript.done" => Some(Event::Said {
                item: word("item_id").unwrap_or_default(),
                text: word("transcript").and_then(spoken)?,
            }),
            "response.function_call_arguments.done" => {
                let wish = Wish {
                    id: word("call_id")?,
                    tool: word("name")?,
                    // One that can't be read is answered like any other wrong input...
                    arguments: word("arguments")
                        .and_then(|arguments| serde_json::from_str(&arguments).ok())
                        .unwrap_or_default(),
                };
                self.wishes.entry(word("response_id")?).or_default().push(wish);

                None
            }
            "response.done" => {
                self.is_answering = false;
                let response = &event["response"];
                let wishes = self.wishes.remove(response["id"].as_str()?)?;

                (response["status"] == "completed").then_some(Event::Wishes(wishes))
            }
            "openrouter.session.cost" => event["cost_dollars"].as_f64().map(Event::Cost),
            "error" => {
                let code = event["error"]["code"].as_str().unwrap_or("unknown");
                // What it can't do is only left out, and the line stays open...
                tracing::warn!(code, "a voice model said that something is wrong");
                self.problem = Some(code.to_owned());

                None
            }
            _ => None,
        }
    }
}

/// Silence is written down as nothing.
fn spoken(text: String) -> Option<String> {
    let text = text.trim();

    (!text.is_empty()).then(|| text.to_owned())
}

#[cfg(test)]
mod tests {
    use tokio_tungstenite::tungstenite::protocol::Role;

    use super::*;

    #[test]
    fn only_openai_runs_its_own_models() {
        let provider = |model| {
            let address = address(model).expect("an address");
            let mut pairs = address.query_pairs();

            pairs
                .find(|(name, _)| name == "provider")
                .map(|(_, value)| value.into_owned())
        };

        assert_eq!(
            provider("openai/gpt-realtime-2.1").as_deref(),
            Some(r#"{"only":["openai"]}"#)
        );
        assert_eq!(provider("x-ai/grok-voice"), None);
    }

    #[tokio::test]
    async fn a_session_is_set_up_and_read() {
        let (ours, theirs) = tokio::io::duplex(64 * 1024);
        let mut theirs = WebSocketStream::from_raw_socket(theirs, Role::Server, None).await;
        let setup = Setup {
            model: "openai/gpt-realtime-2.1",
            instructions: "Be brief.",
            tools: json!([{ "type": "function", "name": "end_call" }]),
            sound: Sound::Phone,
        };
        let mut session = Session::over(ours, &setup).await.expect("a session");
        let first = theirs.next().await.expect("something").expect("a message");
        let first: Value = serde_json::from_str(first.to_text().expect("text")).expect("json");

        assert_eq!(first["session"]["audio"]["input"]["format"]["type"], "audio/pcmu");
        assert_eq!(first["session"]["audio"]["output"]["format"]["type"], "audio/pcmu");
        assert_eq!(
            first["session"]["audio"]["input"]["transcription"]["model"],
            "gpt-transcribe"
        );

        let wish = |response: &str, id: &str| {
            json!({
                "type": "response.function_call_arguments.done",
                "response_id": response,
                "call_id": id,
                "name": "end_call",
                "arguments": r#"{"outcome":"Booked"}"#,
            })
        };

        for event in [
            json!({ "type": "session.updated" }),
            json!({ "type": "response.output_audio.delta", "item_id": "i1", "delta": "//8=" }),
            json!({ "type": "response.output_audio_transcript.done", "item_id": "i1", "transcript": " Hello. " }),
            json!({ "type": "input_audio_buffer.speech_started" }),
            // It was cut off, so it doesn't want that any more...
            wish("r1", "c1"),
            json!({ "type": "response.done", "response": { "id": "r1", "status": "cancelled" } }),
            json!({ "type": "conversation.item.input_audio_transcription.completed", "transcript": " " }),
            json!({ "type": "conversation.item.input_audio_transcription.completed", "transcript": "Friday?" }),
            wish("r2", "c2"),
            json!({ "type": "response.done", "response": { "id": "r2", "status": "completed" } }),
            json!({ "type": "openrouter.session.cost", "cost_dollars": 0.25 }),
            json!({ "type": "error", "error": { "code": "budget_exhausted" } }),
        ] {
            theirs.send(Message::text(event.to_string())).await.expect("sent");
        }

        theirs.close(None).await.expect("closed");

        for expected in [
            Event::Sound {
                item: "i1".to_owned(),
                sound: "//8=".to_owned(),
            },
            Event::Said {
                item: "i1".to_owned(),
                text: "Hello.".to_owned(),
            },
            Event::Interrupted,
            Event::Heard("Friday?".to_owned()),
            Event::Wishes(vec![Wish {
                id: "c2".to_owned(),
                tool: "end_call".to_owned(),
                arguments: json!({ "outcome": "Booked" }),
            }]),
            Event::Cost(0.25),
            Event::Closed(Some("budget_exhausted".to_owned())),
        ] {
            assert_eq!(session.next().await, expected);
        }
    }
}
