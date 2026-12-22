use laravel::ai::{ContentPart, Message, PendingApproval, Role, ToolCall, ToolOutput, ToolResult};
use laravel::db::{self, values};
use serde::Serialize;
use serde_json::Value;

use crate::models::Nano;

const MAX_ROWS: u64 = 200;

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Entry {
    Said {
        by: Role,
        text: String,
    },
    Used {
        id: String,
        tool: String,
        arguments: Value,
        output: Option<ToolOutput>,
        failed: bool,
        denied: bool,
    },
}

#[derive(db::FromRow)]
struct Row {
    status: String,
    payload: String,
}

pub struct Transcript {
    messages: Vec<Message>,
    awaiting_approval: bool,
}

impl Transcript {
    pub async fn load(nano: &Nano) -> laravel::Result<Self> {
        let mut rows = db::table("agent_conversation_messages")
            .select(["status", "payload"])
            .filter(db::col("conversation_id").eq(nano.conversation_id.as_str()))
            .order_by(db::col("id").desc())
            .limit(MAX_ROWS)
            .get::<Row>()
            .await?;

        rows.reverse();

        let mut messages = Vec::with_capacity(rows.len());
        let mut awaiting_approval = false;

        for row in rows {
            let message: Message = serde_json::from_str(&row.payload)?;

            if message.role == Role::Assistant {
                awaiting_approval = row.status == "awaiting_approval";
            }

            messages.push(message);
        }

        Ok(Self {
            messages,
            awaiting_approval,
        })
    }

    pub fn entries(&self) -> Vec<Entry> {
        let mut entries = Vec::new();

        for message in &self.messages {
            for part in &message.content {
                match part {
                    ContentPart::Text { text } if !text.is_empty() => entries.push(Entry::Said {
                        by: message.role,
                        text: text.clone(),
                    }),
                    ContentPart::ToolCall(call) => entries.push(Entry::Used {
                        id: call.id.clone(),
                        tool: call.name.clone(),
                        arguments: call.arguments.clone(),
                        output: None,
                        failed: false,
                        denied: false,
                    }),
                    ContentPart::ToolResult(result) => record_result(&mut entries, result),
                    _ => {}
                }
            }
        }

        entries
    }

    /// The tool calls waiting for the owner's answer.
    pub fn pending_approvals(&self) -> Vec<PendingApproval> {
        if !self.awaiting_approval {
            return Vec::new();
        }

        self.unanswered_calls()
            .into_iter()
            .map(|call| PendingApproval {
                id: call.id,
                tool: call.name,
                arguments: call.arguments,
                reason: None,
            })
            .collect()
    }

    /// Answer tool calls cut off by a crash or restart, because providers reject a history that
    /// has a call without a result.
    pub async fn settle_interrupted_calls(&self, nano: &Nano) -> laravel::Result<()> {
        let results: Vec<_> = self.unanswered_calls().into_iter().map(interrupted).collect();

        if results.is_empty() {
            return Ok(());
        }

        db::table("agent_conversation_messages")
            .insert(values! {
                conversation_id: nano.conversation_id.as_str(),
                agent: "NanoAgent",
                role: "tool",
                status: "completed",
                content: "",
                payload: serde_json::to_string(&Message::tool_results(results))?,
                created_at: laravel::now().timestamp(),
            })
            .await?;

        Ok(())
    }

    fn unanswered_calls(&self) -> Vec<ToolCall> {
        let Some(last) = self
            .messages
            .iter()
            .rposition(|message| message.role == Role::Assistant)
        else {
            return Vec::new();
        };

        let answered: Vec<_> = self.messages[last + 1..]
            .iter()
            .flat_map(|message| &message.content)
            .filter_map(|part| match part {
                ContentPart::ToolResult(result) => Some(result.id.as_str()),
                _ => None,
            })
            .collect();

        self.messages[last]
            .content
            .iter()
            .filter_map(|part| match part {
                ContentPart::ToolCall(call) if !answered.contains(&call.id.as_str()) => Some(call.clone()),
                _ => None,
            })
            .collect()
    }
}

fn record_result(entries: &mut [Entry], result: &ToolResult) {
    let call = entries
        .iter_mut()
        .rev()
        .find(|entry| matches!(entry, Entry::Used { id, .. } if *id == result.id));

    if let Some(Entry::Used {
        output, failed, denied, ..
    }) = call
    {
        *output = Some(result.output.clone());
        *failed = result.failed;
        *denied = result.denied;
    }
}

fn interrupted(call: ToolCall) -> ToolResult {
    ToolResult {
        id: call.id,
        name: call.name,
        arguments: call.arguments,
        output: ToolOutput::text("Interrupted before finishing. It may have partly run."),
        result_id: call.result_id,
        failed: true,
        denied: false,
    }
}
