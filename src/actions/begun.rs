//! The step whose tools run right now.
//!
//! The framework saves a step once all its tools are done. If the server stopped before that, nothing would say
//! that they had begun, and the nano would do all of it again. So we save the step before its first tool runs.
//! When the framework saves it too, the trigger `finish_begun_step` puts what it has into our row, in the same
//! transaction. The step keeps its ID and the calls that `transcripts::started` wrote down.

use std::sync::{Arc, Mutex, PoisonError};

use laravel::ai::{Message, PendingPrompt, StepResponse, ToolCall, middleware_fn};
use laravel::db::{self, values};
use serde_json::json;

use crate::actions::deliveries::meta;
use crate::ai::NanoAgent;
use crate::models::{Nano, Run};

/// Save each step of a prompt before its first tool runs.
pub fn save_before_tools(prompt: PendingPrompt<NanoAgent>, run: &Run, nano: &Nano) -> PendingPrompt<NanoAgent> {
    let latest = Arc::new(Latest {
        meta: meta(run, run.trigger),
        conversation_id: nano.conversation_id.to_string(),
        answer: Mutex::new(None),
        saving: tokio::sync::Mutex::new(()),
    });
    let heard = Arc::clone(&latest);

    prompt
        .middleware(middleware_fn(move |step, next| {
            let latest = Arc::clone(&heard);

            async move {
                let answer = next.run(step).await?;

                Ok(answer.on_complete(move |response| latest.set(Some(response.clone()))))
            }
        }))
        .on_tool_start(move |_: &ToolCall| {
            let latest = Arc::clone(&latest);

            async move {
                if let Err(error) = latest.save().await {
                    laravel::report(error);
                }
            }
        })
}

/// The latest answer, until it's saved.
struct Latest {
    meta: serde_json::Value,
    conversation_id: String,
    answer: Mutex<Option<StepResponse>>,
    saving: tokio::sync::Mutex<()>,
}

impl Latest {
    fn set(&self, answer: Option<StepResponse>) {
        *self.answer.lock().unwrap_or_else(PoisonError::into_inner) = answer;
    }

    /// Several tools can start at once, and none may run before the step is saved. Tools of a step that waited
    /// for its owner find nothing to save here, because that one has been saved for long.
    async fn save(&self) -> laravel::Result<()> {
        let _saving = self.saving.lock().await;
        let answer = self.answer.lock().unwrap_or_else(PoisonError::into_inner).clone();

        let Some(answer) = answer else {
            return Ok(());
        };

        let mut meta = self.meta.clone();
        meta["begun"] = json!(true);
        meta["provider"] = json!(answer.provider);
        meta["model"] = json!(answer.model);
        let usage = serde_json::to_string(&answer.usage)?;
        let message = Message::assistant_step(
            answer.text,
            answer.reasoning,
            answer.tool_calls,
            answer.replay_blocks,
            Some(answer.provider),
        );

        db::table("agent_conversation_messages")
            .insert(values! {
                conversation_id: self.conversation_id.as_str(),
                agent: "NanoAgent",
                role: "assistant",
                status: "completed",
                content: message.text(),
                payload: serde_json::to_string(&message)?,
                usage: usage,
                meta: meta.to_string(),
                created_at: laravel::now(),
            })
            .await?;
        self.set(None);

        Ok(())
    }
}
